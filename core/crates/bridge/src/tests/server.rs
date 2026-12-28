//! Who gets in, and what is read of whom.

use std::net::Ipv6Addr;

use super::*;

/// The status of a request with these lines after its first.
#[track_caller]
fn status(port: u16, first: &str, lines: &[String]) -> u16 {
    let head = format!("{first}\r\n{}\r\n\r\n", lines.join("\r\n"));
    send(port, head.as_bytes()).unwrap_or_else(|| panic!("no answer to {head}")).status
}

#[test]
fn a_key_opens_its_own_pane_alone() {
    let desk = Desk::new();
    let (one, two) = (&desk.one, &desk.two);
    let stranger = |pane: &str, key: &str| {
        let agent = Agent { pane: pane.into(), key: key.into(), ..one.clone() };
        agent.ask(1, "ping", json!({})).status
    };
    assert_ne!(one.key, two.key);
    assert_eq!(stranger("one", &one.key), 200);
    assert_eq!(stranger("two", &one.key), 401);
    assert_eq!(stranger("one", &two.key), 401);
    assert_eq!(stranger("nobody", &one.key), 401);
    assert_eq!(stranger("one", ""), 401);
    assert_eq!(stranger("one", &one.key[..63]), 401);
    assert_eq!(stranger("one", &format!("{0}{0}", one.key)), 401);
    let host = format!("Host: 127.0.0.1:{}", one.port);
    let key = format!("Authorization: Bearer {}", one.key);
    let status = |lines: &[&String]| {
        let lines: Vec<_> = lines.iter().map(|line| (*line).clone()).collect();
        status(one.port, "GET /mcp/one HTTP/1.1", &lines)
    };
    assert_eq!(status(&[&host, &key]), 405, "no session, no stream");
    assert_eq!(status(&[&host]), 401);
    assert_eq!(status(&[&host, &key, &key]), 401, "whose is read?");
}

/// Refused before its key is looked at, which it might have from somewhere.
#[test]
fn a_page_in_a_browser_gets_nowhere() {
    let desk = Desk::new();
    let port = desk.one.port;
    let key = format!("Authorization: Bearer {}", desk.one.key);
    let own = format!("Host: 127.0.0.1:{port}");
    let asked = |host: &str, more: &[&str]| {
        let mut lines = vec![host.to_owned(), key.clone(), "Content-Length: 0".into()];
        lines.extend(more.iter().map(|line| (*line).to_owned()));
        status(port, "POST /mcp/one HTTP/1.1", &lines)
    };
    // By another name that leads here: DNS rebinding.
    for host in ["evil.example", &format!("evil.example:{port}"), "127.0.0.1", "127.0.0.1:1", ""] {
        assert_eq!(asked(&format!("Host: {host}"), &[]), 403, "{host}");
    }
    assert_eq!(asked(&format!("Host: localhost:{port}"), &[]), 403);
    for origin in ["https://evil.example", "null", "http://localhost:3000", "", "file://"] {
        assert_eq!(asked(&own, &[&format!("Origin: {origin}")]), 403, "{origin}");
    }
    let ours = format!("Origin: http://127.0.0.1:{port}");
    assert_eq!(asked(&own, &[&ours, "Origin: https://evil.example"]), 403);
    assert_eq!(asked(&own, &[&ours]), 400, "it comes as far as its empty body");
    // Two of them, and which counts?
    assert_eq!(asked(&own, &["Host: evil.example"]), 400);
    let absolute = "POST http://evil.example/mcp/one HTTP/1.1";
    assert_eq!(status(port, absolute, &[own.clone(), key.clone()]), 400);
    assert_eq!(status(port, "POST /mcp/one HTTP/1.1", std::slice::from_ref(&key)), 400, "no host");
    // What a browser asks before a request it wouldn't send unasked.
    let asks = "Access-Control-Request-Method: POST".to_owned();
    let preflight = [own, "Origin: https://evil.example".into(), asks];
    assert_eq!(status(port, "OPTIONS /mcp/one HTTP/1.1", &preflight), 403);
}

#[test]
fn only_what_there_is_is_found() {
    let desk = Desk::new();
    let (port, key) = (desk.one.port, format!("Authorization: Bearer {}", desk.one.key));
    let lines = [format!("Host: 127.0.0.1:{port}"), key];
    for path in
        ["/", "/mcp", "/mcp/", "/mcp/one/x", "/MCP/one", "/hook", "/tools/one", "/%6dcp/one"]
    {
        assert_eq!(status(port, &format!("POST {path} HTTP/1.1"), &lines), 404, "{path}");
    }
    for method in ["PUT", "PATCH", "OPTIONS", "HEAD", "TRACE", "NONSENSE"] {
        assert_eq!(status(port, &format!("{method} /mcp/one HTTP/1.1"), &lines), 405, "{method}");
        assert_eq!(status(port, &format!("{method} /hook/one HTTP/1.1"), &lines), 405, "{method}");
    }
    assert_eq!(status(port, "GET /hook/one HTTP/1.1", &lines), 405);
    assert!(TcpStream::connect((Ipv6Addr::LOCALHOST, port)).is_err(), "127.0.0.1 alone");
}

/// None is heard to the end, and none takes the place of the others for long.
#[test]
fn who_is_slow_or_silent_is_cut() {
    let short = Duration::from_millis(300);
    let limits =
        Limits { reading: 4, head: short, silence: short, body: short * 3, ..Limits::default() };
    let desk = Desk::with(Bridge::WAITS, limits);
    let port = desk.one.port;
    let silent: Vec<_> = (0..12).map(|_| connect(port)).collect();
    let start = Instant::now();
    assert_eq!(desk.one.ask(1, "ping", json!({})).status, 200, "behind twelve that say nothing");
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
    for mut stream in silent {
        // It ends, with a word or without.
        let _ = stream.read_to_end(&mut Vec::new());
    }
    // Half a head, then a head without its body.
    let mut half = connect(port);
    half.write_all(b"POST /mcp/one HTTP/1.1\r\nHost: 127").unwrap();
    let _ = half.read_to_end(&mut Vec::new());
    let back = send(port, desk.one.head("POST", "Content-Length: 9\r\n\r\n{").as_bytes()).unwrap();
    assert_eq!(back.status, 408);
    // A body that never pauses for long and never ends.
    let mut drips = connect(port);
    drips.write_all(desk.one.head("POST", "Content-Length: 999\r\n\r\n").as_bytes()).unwrap();
    let start = Instant::now();
    while drips.write_all(b" ").is_ok() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(short / 6);
    }
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    assert_eq!(desk.one.ask(1, "ping", json!({})).status, 200);
}

#[test]
fn no_more_is_read_than_may_be() {
    let limits = Limits { message: 1000, hook: 100, ..Limits::default() };
    let desk = Desk::with(Bridge::WAITS, limits);
    let (one, port) = (&desk.one, desk.one.port);
    let said = |more: &str| send(port, one.head("POST", more).as_bytes()).unwrap().status;
    // Said at once: it isn't sent, and nobody waits for it.
    assert_eq!(said("Content-Length: 1001\r\n\r\n"), 413);
    assert_eq!(said("Content-Length: 99999999999999999999\r\n\r\n"), 400);
    let chunks = "ff\r\n".to_owned() + &"x".repeat(255) + "\r\n";
    let chunked = format!("Transfer-Encoding: chunked\r\n\r\n{}0\r\n\r\n", chunks.repeat(5));
    assert_eq!(said(&chunked), 413);
    let headers = "X: x\r\n".repeat(20_000);
    // Cut off, it may be gone before it can read why.
    let back = send(port, one.head("POST", &(headers + "\r\n")).as_bytes());
    assert!(back.is_none_or(|back| (400..500).contains(&back.status)));
    let hook = |size: usize| {
        let head = one.head("POST", &format!("Content-Length: {size}\r\n\r\n{}", "x".repeat(size)));
        send(port, head.replace("/mcp/", "/hook/").as_bytes()).unwrap().status
    };
    assert_eq!((hook(100), hook(101)), (202, 413));
}

#[test]
fn what_is_no_request_changes_nothing() {
    let desk = Desk::new();
    let ping = desk.one.head("POST", "Content-Length: 40\r\n\r\n");
    let ping = ping + r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    for (at, _) in ping.char_indices().step_by(7) {
        let mut garbled = ping.clone().into_bytes();
        garbled[at] = 0xff;
        let _ = send(desk.one.port, &garbled);
        let _ = send(desk.one.port, &ping.as_bytes()[at..]);
    }
    let _ = send(desk.one.port, b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03");
    assert_eq!(desk.one.ask(1, "ping", json!({})).status, 200);
}

/// The whole answer is made, and its reader isn't one.
#[test]
fn who_takes_no_answer_is_cut() {
    let limits = Limits { answer: Duration::from_millis(500), ..Limits::default() };
    let desk = Desk::with(Bridge::WAITS, limits);
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "echo_say", "arguments": {"text": "picture"}}});
    let body = call.to_string();
    let mut stream = connect(desk.one.port);
    let head = desk.one.head("POST", &format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    stream.write_all(head.as_bytes()).unwrap();
    stream.read_exact(&mut [0]).unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let mut rest = Vec::new();
    let _ = stream.read_to_end(&mut rest);
    assert!(rest.len() < 16 << 20, "{}", rest.len());
}

/// One after the other, as the agent says them.
#[test]
fn a_hook_reaches_the_window_and_no_tool() {
    let desk = Desk::new();
    let says = |agent: &Agent, event: &str| {
        let more = format!("Content-Length: {}\r\n\r\n{event}", event.len());
        send(agent.port, agent.head("POST", &more).replace("/mcp/", "/hook/").as_bytes()).unwrap()
    };
    for count in 0..20 {
        let back = says(&desk.one, &format!("{count}"));
        assert_eq!((back.status, back.body.as_str()), (202, ""));
    }
    // Else any program here could say that an agent's turn is over.
    let with = |key: &str| Agent { key: key.into(), ..desk.one.clone() };
    let others = Agent { pane: "two".into(), ..desk.one.clone() };
    for stranger in [with(&desk.two.key), with(""), with("a guess"), others] {
        assert_eq!(says(&stranger, "not mine").status, 401, "{} {}", stranger.pane, stranger.key);
    }
    let without = "POST /hook/one HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nContent-Length: 2\r\n\r\n{}";
    let without = without.replace("PORT", &desk.one.port.to_string());
    assert_eq!(send(desk.one.port, without.as_bytes()).unwrap().status, 401);
    let heard: Vec<_> = (0..20).map(|count| ("one".to_owned(), count.to_string())).collect();
    assert_eq!(*lock(&desk.window.hooks), heard);
}

#[test]
fn the_key_is_in_the_environment_and_nowhere_else() {
    let desk = Desk::new();
    let environment = desk.bridge.enter("one", PaneOptions::default()).unwrap();
    let names: Vec<_> = environment.iter().map(|(name, _)| name).collect();
    let all =
        ["OVERTERM_MCP_CONFIG", "OVERTERM_MCP_URL", "OVERTERM_HOOK_URL", "OVERTERM_MCP_TOKEN"];
    assert_eq!(names, all);
    // An app that is started from this terminal hands none of them on.
    assert!(names.iter().all(|name| overterm_platform::is_a_way_in(name.as_ref())));
    let key = environment.get("OVERTERM_MCP_TOKEN").unwrap();
    assert_eq!(key, desk.one.key, "asked again, it is the same");
    let shown = format!("{environment:?} {:?}", desk.bridge);
    assert!(shown.contains("OVERTERM_MCP_TOKEN") && !shown.contains(key), "{shown}");
    let file = std::path::PathBuf::from(environment.get("OVERTERM_MCP_CONFIG").unwrap());
    let config = std::fs::read_to_string(&file).unwrap();
    assert!(config.contains("Bearer ${OVERTERM_MCP_TOKEN}") && !config.contains(key), "{config}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // Nor in what it answers, or logs of a call that sent it.
    let own = json!({"text": format!("Bearer {key}"), "authorization": key});
    let said = desk.one.call(1, "echo_say", own);
    assert!(!said.body.contains(key), "{said:?}");
    let logged = format!("{:?}", desk.bridge.calls("one"));
    assert!(logged.contains("echo_say") && !logged.contains(key), "{logged}");
    desk.bridge.leave("one");
    assert!(!file.exists());
    assert_eq!(desk.one.ask(1, "ping", json!({})).status, 401, "gone with its pane");
    assert_eq!(desk.two.ask(1, "ping", json!({})).status, 200);
    assert!(desk.bridge.calls("one").is_empty());
    let again = Agent::new(&desk.bridge, "one");
    assert_ne!(again.key, key, "a new one");
}

#[test]
fn a_panes_name_is_one_for_an_address_and_a_file() {
    let desk = Desk::new();
    for name in ["", "../up", "a/b", "a b", "a.json", "ü", "a\0b", &"x".repeat(65)] {
        let refused = desk.bridge.enter(name, PaneOptions::default());
        assert!(matches!(refused, Err(crate::PaneError::Name)), "{name}");
        desk.bridge.leave(name);
    }
    assert!(
        desk.bridge.enter("3F2504E0-4F89-11D3-9A0C-0305E82C3301", PaneOptions::default()).is_ok()
    );
}

#[test]
fn an_earlier_runs_files_go_and_no_others() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["old.json", "notes.txt", ".hidden.json"] {
        std::fs::write(folder.path().join(name), "{}").unwrap();
    }
    std::fs::create_dir(folder.path().join("folder.json")).unwrap();
    let options = Options { folder: folder.path().to_owned(), version: "1".into() };
    let window = Arc::new(Window::default());
    let _bridge = Bridge::new(options, features(&Arc::default()), window).unwrap();
    let mut left: Vec<_> =
        std::fs::read_dir(folder.path()).unwrap().map(|it| it.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, [".hidden.json", "folder.json", "notes.txt"]);
}

/// From inside a container it goes by another name, and is given less.
#[test]
fn an_agent_in_a_container_has_its_own_name_for_the_bridge() {
    let desk = Desk::new();
    let port = desk.one.port;
    let container = crate::Container { host: "host.docker.internal".into(), port: None };
    let inside = PaneOptions { container: Some(container) };
    let environment = desk.bridge.enter("boxed", inside).unwrap();
    assert_eq!(environment.get("OVERTERM_MCP_CONFIG"), None, "it has a folder of its own");
    let address = format!("http://host.docker.internal:{port}/mcp/boxed");
    assert_eq!(environment.get("OVERTERM_MCP_URL"), Some(address.as_str()));
    let config = environment.config().unwrap();
    assert_eq!(config["mcpServers"]["overterm-browser"]["url"], address);
    let key = environment.get("OVERTERM_MCP_TOKEN").unwrap();
    let ping = |pane: &str, key: &str| {
        let host = format!("Host: host.docker.internal:{port}");
        let lines = [host, format!("Authorization: Bearer {key}"), "Content-Length: 0".into()];
        status(port, &format!("POST /mcp/{pane} HTTP/1.1"), &lines)
    };
    assert_eq!(ping("boxed", key), 400, "as far as its empty body");
    assert_eq!(ping("one", &desk.one.key), 403, "nobody else has that name");
    let boxed = Agent { pane: "boxed".into(), key: key.to_owned(), ..desk.one.clone() };
    assert_eq!(boxed.tools(), ["browser_click"]);
    assert_eq!(
        boxed.text("echo_say", json!({"text": "hello"})),
        "echo_say isn't available to an agent in a container: it gets Overterm's browser and API client tools only."
    );
}

/// The running panes find it where it was.
#[test]
fn it_listens_while_there_is_something_to_give() {
    let folder = tempfile::tempdir().unwrap();
    let options = Options { folder: folder.path().to_owned(), version: "1".into() };
    let (window, echo) = (Arc::new(Window::default()), Arc::new(Echo::default()));
    let features = features(&echo).into_iter().take(1).collect();
    let bridge = Bridge::new(options, features, window.clone()).unwrap();
    let agent = Agent::new(&bridge, "one");
    for _ in 0..3 {
        assert_eq!(agent.ask(1, "ping", json!({})).status, 200);
        echo.is_off.store(true, Ordering::SeqCst);
        bridge.update().unwrap();
        assert_eq!(bridge.port(), None);
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, agent.port)).is_err());
        assert!(bridge.enter("two", PaneOptions::default()).unwrap().is_empty());
        echo.is_off.store(false, Ordering::SeqCst);
        bridge.update().unwrap();
        assert_eq!(bridge.port(), Some(agent.port));
    }
    // For the hooks alone it listens too, and says nothing of tools.
    echo.is_off.store(true, Ordering::SeqCst);
    window.takes_hooks.store(true, Ordering::SeqCst);
    bridge.update().unwrap();
    let environment = bridge.enter("two", PaneOptions::default()).unwrap();
    let names: Vec<_> = environment.iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["OVERTERM_HOOK_URL", "OVERTERM_MCP_TOKEN"]);
}

/// Not by a call that hears nothing, a question, a stream or half a request.
#[test]
fn nothing_keeps_the_app_from_quitting() {
    let mut desk = Desk::new();
    desk.echo.writes.store(true, Ordering::SeqCst);
    desk.two.begin();
    let mut stream = desk.two.stream();
    let held = desk.one.calls(1, "echo_hold", json!({}));
    let asks = desk.one.calls(2, "echo_write", json!({"text": "it"}));
    desk.question();
    let mut half = connect(desk.one.port);
    half.write_all(b"POST /mcp").unwrap();
    let Desk { bridge, echo, folder: _folder, .. } = desk;
    let start = Instant::now();
    drop(bridge);
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    assert_eq!(stream.next(), None);
    let _ = half.read_to_end(&mut Vec::new());
    let _ = (held.join(), asks.join());
    eventually("both heard", || echo.done().len() >= 3);
    let mut done = echo.done();
    done.sort();
    assert_eq!(done, ["GivenUp", "began", "was given up"]);
}
