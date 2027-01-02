//! The MCP inspector against a stand-in Streamable HTTP server on
//! 127.0.0.1: the checkout's `.mcp.json` listed, a click connecting, its
//! tools called (the arguments checked first), a resource read, a prompt
//! got, the log, a server added here and removed, the inspector closed.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};

use gpui::TestAppContext;
use serde_json::{Value, json};

use super::Stage;
use crate::mcp::{State, Tab};

/// One request a connection: its method and body.
fn take(stream: &mut TcpStream) -> Option<(String, HashMap<String, String>, String)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let end = loop {
        if let Some(end) = buffer.windows(4).position(|it| it == b"\r\n\r\n") {
            break end;
        }
        let count = stream.read(&mut chunk).ok()?;
        if count == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..count]);
    };
    let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let method = lines.next()?.split(' ').next()?.to_owned();
    let headers: HashMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
        .collect();
    let length: usize = headers.get("content-length").and_then(|it| it.parse().ok()).unwrap_or(0);
    let mut body = buffer[end + 4..].to_vec();
    while body.len() < length {
        let count = stream.read(&mut chunk).ok()?;
        if count == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..count]);
    }
    Some((method, headers, String::from_utf8_lossy(&body).into_owned()))
}

fn respond(stream: &mut TcpStream, status: u16, headers: &[(&str, &str)], body: &str) {
    let mut head = format!("HTTP/1.1 {status} X\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

/// The stand-in's answer to one MCP message.
fn answer(stream: &mut TcpStream) {
    let Some((method, _, body)) = take(stream) else { return };
    if method != "POST" {
        return respond(stream, 200, &[], "");
    }
    let Ok(message) = serde_json::from_str::<Value>(&body) else {
        return respond(stream, 400, &[], "");
    };
    let Some(id) = message.get("id").cloned() else { return respond(stream, 202, &[], "") };
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
            "serverInfo": {"name": "stand-in", "version": "1.0"},
            "instructions": "Be kind."
        }),
        "tools/list" => json!({"tools": [{
            "name": "echo", "description": "Says it back",
            "annotations": {"readOnlyHint": true},
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}
        }]}),
        "tools/call" => {
            let text = params["arguments"]["text"].as_str().unwrap_or_default();
            json!({"content": [{"type": "text", "text": format!("said {text}")}]})
        }
        "resources/list" => {
            json!({"resources": [{"uri": "note://one", "name": "One", "mimeType": "text/plain"}]})
        }
        "resources/templates/list" => json!({"resourceTemplates": []}),
        "resources/read" => json!({"contents": [{"uri": params["uri"], "text": "the first note"}]}),
        "prompts/list" => {
            json!({"prompts": [{"name": "greet", "arguments": [{"name": "who", "required": true}]}]})
        }
        "prompts/get" => {
            json!({"messages": [{"role": "user", "content": {"type": "text", "text": format!("Hello, {}", params["arguments"]["who"].as_str().unwrap_or_default())}}]})
        }
        _ => json!({}),
    };
    let reply = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
    respond(stream, 200, &[("Content-Type", "application/json")], &reply);
}

fn start() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            std::thread::spawn(move || answer(&mut stream));
        }
    });
    port
}

fn state(stage: &mut Stage) -> Option<State> {
    stage.cx.update(|_, cx| {
        let hub = stage.hub.read(cx);
        let id = hub.mcp.selected.clone()?;
        Some(hub.mcp.state(&id))
    })
}

fn outcome(stage: &mut Stage) -> Option<Value> {
    stage.cx.update(|_, cx| stage.hub.read(cx).mcp.shown.outcome.clone().map(|it| it.value))
}

#[gpui::test]
fn a_checkouts_server_inspected(cx: &mut TestAppContext) {
    let port = start();
    let mut stage = Stage::new(cx);
    let config = json!({"mcpServers": {"notes": {"type": "http", "url": format!("http://127.0.0.1:{port}/mcp")}}});
    std::fs::write(stage.path(".mcp.json"), config.to_string()).unwrap();
    stage.shown();
    stage.until("listed", |it| it.cx.update(|_, cx| !it.hub.read(cx).mcp.servers.is_empty()));
    let source = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.servers[0].source.title());
    assert_eq!(source, ".mcp.json");

    // A click: inspected, connected, its lists read.
    stage.press("mcp server 0");
    stage.until("connected", |it| state(it) == Some(State::Connected));
    stage.until("listed", |it| it.cx.update(|_, cx| !it.hub.read(cx).mcp.shown.tools.is_empty()));
    let (info, instructions) = stage.cx.update(|_, cx| {
        let shown = &stage.hub.read(cx).mcp.shown;
        (shown.server_info["name"].clone(), shown.instructions.clone())
    });
    assert_eq!((info, instructions.as_deref()), (json!("stand-in"), Some("Be kind.")));

    // A tool picked: its skeleton; called — the arguments checked first.
    stage.press("mcp item 0");
    let page = stage.page();
    let view = stage.cx.update(|_, cx| page.read(cx).mcp_view.clone().unwrap());
    let arguments = stage.cx.update(|_, cx| view.read(cx).arguments.read(cx).text().to_string());
    assert_eq!(arguments, "{\n  \"text\": \"\"\n}");
    stage.cx.update(|window, cx| {
        let editor = view.read(cx).arguments.clone();
        editor.update(cx, |it, cx| it.set_text("{}", window, cx));
    });
    stage.press("mcp call");
    let problems = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.shown.problems.clone());
    assert_eq!(problems, ["“text” is required."]);
    stage.cx.update(|window, cx| {
        let editor = view.read(cx).arguments.clone();
        editor.update(cx, |it, cx| it.set_text("{\"text\": \"hi\"}", window, cx));
    });
    stage.press("mcp call");
    stage.until("called", |it| outcome(it).is_some());
    assert_eq!(outcome(&mut stage).unwrap()["content"][0]["text"], "said hi");

    // A resource read as it is picked.
    stage.press("mcp tab 1");
    stage.press("mcp item 0");
    stage.until("read", |it| outcome(it).is_some());
    assert_eq!(outcome(&mut stage).unwrap()["contents"][0]["text"], "the first note");

    // A prompt got with its argument.
    stage.press("mcp tab 2");
    stage.press("mcp item 0");
    stage.cx.update(|_, cx| {
        let field = view.read(cx).prompt_fields[0].2.clone();
        field.update(cx, |it, cx| it.set_text("Ada", cx));
    });
    stage.press("mcp get prompt");
    stage.until("got", |it| outcome(it).is_some());
    assert_eq!(outcome(&mut stage).unwrap()["messages"][0]["content"]["text"], "Hello, Ada");

    // Every message both ways, in the log.
    stage.press("mcp tab 4");
    let (tab, logged) = stage.cx.update(|_, cx| {
        let hub = stage.hub.read(cx);
        let id = hub.mcp.selected.clone().unwrap();
        (hub.mcp.tab, hub.mcp.logs.get(&id).map_or(0, Vec::len))
    });
    assert_eq!(tab, Tab::Log);
    assert!(logged >= 10, "{logged}");

    stage.press("mcp close");
    assert!(!stage.update(|page, _, _| page.shows_mcp));
}

#[gpui::test]
fn a_server_added_here_is_kept_and_removed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    stage.press("mcp add");
    let (name, reach) = stage.update(|page, _, _| page.adding_mcp.clone().unwrap());
    stage.cx.update(|_, cx| {
        name.update(cx, |it, cx| it.set_text("docs", cx));
        reach.update(cx, |it, cx| it.set_text("http://127.0.0.1:9/mcp", cx));
    });
    stage.press("mcp add server");
    let servers = stage.cx.update(|_, cx| {
        stage
            .hub
            .read(cx)
            .mcp
            .servers
            .iter()
            .map(|it| (it.id(), it.transport.summary()))
            .collect::<Vec<_>>()
    });
    assert_eq!(servers, [("overterm:docs".to_owned(), "http://127.0.0.1:9/mcp".to_owned())]);
    assert!(stage.update(|page, _, _| page.adding_mcp.is_none()));
    // Nothing reaches it: failed, said.
    stage.press("mcp server 0");
    stage.until("failed", |it| matches!(state(it), Some(State::Failed(_))));
    let removed =
        stage.cx.update(|_, cx| stage.hub.update(cx, |it, cx| it.remove_mcp("overterm:docs", cx)));
    assert_eq!(removed, Ok(()));
    assert!(stage.cx.update(|_, cx| stage.hub.read(cx).mcp.servers.is_empty()));
}
