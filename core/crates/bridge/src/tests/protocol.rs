//! What an agent's client and the bridge say to each other.

use std::sync::atomic::AtomicUsize;

use super::*;

#[test]
fn a_client_begins_lists_and_calls() {
    let mut desk = Desk::new();
    let result = desk.one.begin();
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert_eq!(result["serverInfo"]["version"], "1.2.3");
    assert_eq!(result["capabilities"], json!({"tools": {"listChanged": true}}));
    let back = desk.one.tells("notifications/initialized", json!({}));
    assert_eq!((back.status, back.body.as_str()), (202, ""));
    assert_eq!(desk.one.tools(), ["echo_say", "echo_hold", "browser_click"]);
    let back = desk.one.call("a", "echo_say", json!({"text": "hello"}));
    assert_eq!(back.header("content-type"), Some("application/json"));
    assert_eq!(back.header("connection"), Some("close"));
    let content = json!([{"type": "text", "text": "hello"}]);
    let expected = json!({"jsonrpc": "2.0", "id": "a", "result": {"content": content}});
    assert_eq!(back.json(), expected);
}

/// The one in every pane's shell, with what the pane's environment has.
#[test]
fn the_overterm_command_gets_on_with_it() {
    let desk = Desk::new();
    let environment = desk.bridge.enter("one", PaneOptions::default()).unwrap();
    let network = overterm_cli::http::Http(overterm_net::Net::new().unwrap());
    let run = |words: &[&str]| {
        let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
        let environment = |name: &str| environment.get(name).map(str::to_owned);
        overterm_cli::run(&words, &environment, &network, &Vec::new)
    };
    let tools = run(&["tools"]);
    assert_eq!(tools.code, 0, "{tools:?}");
    assert!(tools.out.contains("echo_say"), "{tools:?}");
    assert!(desk.bridge.behind().is_empty());
    let said = run(&["call", "echo_say", "text=hello"]);
    assert_eq!((said.out.as_str(), said.code), ("hello\n", 0), "{said:?}");
    assert_eq!(run(&["call", "echo_say"]).code, 2, "the call is wrong");
    assert_ne!(run(&["call", "echo_say", "text=refuse"]).code, 0);
    assert!(desk.bridge.calls("one").iter().all(|call| call.by_command));
    desk.bridge.leave("one");
    assert_ne!(run(&["tools"]).code, 0);
}

/// A client that speaks a newer one tries it, reads this, and begins as before.
#[test]
fn a_version_that_is_not_spoken_is_said_to_be_none() {
    let mut desk = Desk::new();
    desk.one.begin();
    let ping = |version: &str| {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();
        let more = format!(
            "MCP-Protocol-Version: {version}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        send(desk.one.port, desk.one.head("POST", &more).as_bytes()).unwrap()
    };
    for version in ["2025-06-18", "2025-11-25"] {
        assert_eq!(ping(version).status, 200, "{version}");
    }
    for version in ["2026-07-28", "2024-11-05", "x", ""] {
        let back = ping(version);
        assert_eq!(back.status, 400, "{version}");
        let error = &back.json()["error"];
        assert_eq!(error["code"], -32600);
        // Whoever speaks none of them has a sentence to show.
        let said = "Unsupported protocol version. Spoken here: 2025-11-25, 2025-06-18";
        assert_eq!(error["message"], said);
    }
    // Before there is a session none is agreed on yet.
    for asked in ["2024-11-05", "2026-07-28"] {
        let result = desk.one.ask(1, "initialize", json!({"protocolVersion": asked})).json();
        assert_eq!(result["result"]["protocolVersion"], "2025-11-25", "{asked}");
    }
}

#[test]
fn a_session_is_its_panes_and_ends() {
    let mut desk = Desk::new();
    desk.one.begin();
    desk.two.begin();
    let ping = |agent: &Agent| agent.ask(1, "ping", json!({})).status;
    assert_eq!((ping(&desk.one), ping(&desk.two)), (200, 200));
    let stranger = Agent { session: desk.two.session.clone(), ..desk.one.clone() };
    assert_eq!(ping(&stranger), 404, "another pane's");
    assert_eq!(stranger.tells("notifications/initialized", json!({})).status, 404);
    let ends =
        |agent: &Agent| send(agent.port, agent.head("DELETE", "\r\n").as_bytes()).unwrap().status;
    assert_eq!(ends(&stranger), 404);
    assert_eq!((ends(&desk.one), ends(&desk.one)), (200, 404));
    assert_eq!((ping(&desk.one), ping(&desk.two)), (404, 200));
    // One that names none is served.
    desk.one.session = None;
    assert_eq!((ping(&desk.one), ends(&desk.one)), (200, 200));
}

#[test]
fn a_pane_keeps_its_newest_sessions() {
    let mut desk = Desk::new();
    let sessions: Vec<_> = (0..10)
        .map(|_| {
            desk.one.begin();
            desk.one.clone()
        })
        .collect();
    let kept: Vec<_> =
        sessions.iter().map(|agent| agent.ask(1, "ping", json!({})).status == 200).collect();
    assert_eq!(kept, [[false; 2].as_slice(), &[true; 8]].concat());
}

#[test]
fn an_agent_is_told_once_that_its_tools_changed() {
    let mut desk = Desk::new();
    desk.one.begin();
    desk.two.begin();
    assert_eq!(desk.one.tools().len(), 3);
    let one = desk.one.stream().heard();
    // This one never read a list, so none has changed for it.
    let two = desk.two.stream().heard();
    let next = || one.recv_timeout(Duration::from_secs(20)).unwrap();
    let nothing = |heard: &mpsc::Receiver<_>| {
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(heard.try_recv(), Err(mpsc::TryRecvError::Empty));
    };
    let changed = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}";
    desk.bridge.update().unwrap();
    nothing(&one);
    assert!(desk.bridge.behind().is_empty());

    desk.echo.writes.store(true, Ordering::SeqCst);
    for _ in 0..3 {
        desk.bridge.update().unwrap();
    }
    assert_eq!(next().as_deref(), Some(changed));
    nothing(&one);
    assert_eq!(desk.bridge.behind(), ["one"]);
    // Back to what it has: that is no news, but the next change is.
    desk.echo.writes.store(false, Ordering::SeqCst);
    desk.bridge.update().unwrap();
    nothing(&one);
    desk.echo.writes.store(true, Ordering::SeqCst);
    desk.bridge.update().unwrap();
    assert_eq!(next().as_deref(), Some(changed));
    assert_eq!(desk.one.tools().len(), 4);
    assert!(desk.bridge.behind().is_empty());
    desk.bridge.update().unwrap();
    nothing(&one);
    nothing(&two);
}

/// What changed while nobody listened is told to who listens then.
#[test]
fn a_stream_that_opens_late_hears_what_it_missed() {
    let mut desk = Desk::new();
    desk.one.begin();
    desk.one.tools();
    desk.echo.writes.store(true, Ordering::SeqCst);
    desk.bridge.update().unwrap();
    let mut events = desk.one.stream();
    assert!(events.next().unwrap().contains("list_changed"));
}

#[test]
fn a_session_has_one_stream_and_it_ends_with_what_it_is_of() {
    let mut desk = Desk::new();
    assert_eq!(send(desk.one.port, desk.one.head("GET", "\r\n").as_bytes()).unwrap().status, 405);
    desk.one.begin();
    let mut older = desk.one.stream();
    let mut newer = desk.one.stream();
    assert_eq!(older.next(), None);
    send(desk.one.port, desk.one.head("DELETE", "\r\n").as_bytes()).unwrap();
    assert_eq!(newer.next(), None);
    desk.one.begin();
    let mut events = desk.one.stream();
    desk.bridge.leave("one");
    assert_eq!(events.next(), None);
}

/// Some clients give up a stream that says nothing for five minutes.
#[test]
fn a_stream_says_that_it_is_alive() {
    let limits = Limits {
        alive: Duration::from_millis(100),
        answer: Duration::from_millis(200),
        ..Limits::default()
    };
    let mut desk = Desk::with(Bridge::WAITS, limits);
    desk.one.begin();
    let mut events = desk.one.stream();
    for _ in 0..8 {
        assert_eq!(events.next().as_deref(), Some(": keep-alive"));
    }
}

#[test]
fn a_client_that_goes_takes_its_stream_with_it() {
    let mut desk = Desk::new();
    desk.one.begin();
    let events = desk.one.stream();
    let has = || desk.bridge.core().panes.with("one", |pane| pane.sessions.has_a_stream());
    assert_eq!(has(), Some(true));
    drop(events);
    eventually("it is gone", || has() == Some(false));
    assert_eq!(desk.one.ask(1, "ping", json!({})).status, 200, "its session stays");
}

// A call that is given up

#[test]
fn a_call_that_is_given_up_ends_and_says_nothing() {
    let mut desk = Desk::new();
    desk.one.begin();
    let call = desk.one.calls(7, "echo_hold", json!({}));
    eventually("it began", || desk.echo.done() == ["began"]);
    // Not by another id, another session or another pane.
    desk.two.begin();
    let mut second = desk.one.clone();
    second.begin();
    let gives_up = |agent: &Agent, id: Value| {
        let back = agent.tells("notifications/cancelled", json!({"requestId": id}));
        assert_eq!(back.status, 202);
    };
    gives_up(&desk.one, json!(8));
    gives_up(&desk.one, json!("7"));
    gives_up(&second, json!(7));
    gives_up(&desk.two, json!(7));
    gives_up(&desk.one, json!(null));
    assert_eq!(desk.one.tells("notifications/cancelled", json!({})).status, 202);
    std::thread::sleep(Duration::from_millis(100));
    assert!(!call.is_finished());
    assert_eq!(desk.echo.done(), ["began"]);
    gives_up(&desk.one, json!(7));
    let back = call.join().unwrap();
    assert_eq!((back.status, back.body.as_str()), (202, ""));
    eventually("the tool heard", || desk.echo.done() == ["began", "was given up"]);
    eventually("it is said", || desk.bridge.calls("one")[0].outcome == crate::Outcome::GivenUp);
    gives_up(&desk.one, json!(7));
}

/// Two clients of a pane without a session may use one id: neither ends the
/// other's.
#[test]
fn a_call_that_may_be_another_ones_is_not_given_up() {
    let desk = Desk::new();
    let calls = [(); 2].map(|()| desk.one.calls(1, "echo_hold", json!({})));
    eventually("both began", || desk.echo.done().len() == 2);
    desk.one.tells("notifications/cancelled", json!({"requestId": 1}));
    desk.echo.go.store(true, Ordering::SeqCst);
    for call in calls {
        assert_eq!(text(&call.join().unwrap()), "done");
    }
}

/// The protocol: a lost connection is no cancelling. What was begun is ended.
#[test]
fn a_client_that_goes_leaves_its_call_running() {
    let desk = Desk::new();
    let mut stream = connect(desk.one.port);
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "echo_hold", "arguments": {}}})
    .to_string();
    let head = desk.one.head("POST", &format!("Content-Length: {}\r\n\r\n{call}", call.len()));
    stream.write_all(head.as_bytes()).unwrap();
    eventually("it began", || desk.echo.done() == ["began"]);
    drop(stream);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(desk.echo.done(), ["began"]);
    desk.echo.go.store(true, Ordering::SeqCst);
    eventually("it ended", || desk.echo.done() == ["began", "ended"]);
}

#[test]
fn a_panes_end_gives_its_calls_up_and_no_others() {
    let desk = Desk::new();
    let [one, two] = [&desk.one, &desk.two].map(|agent| agent.calls(1, "echo_hold", json!({})));
    eventually("both began", || desk.echo.done().len() == 2);
    desk.bridge.leave("one");
    assert_eq!(one.join().unwrap().status, 202);
    eventually("it heard", || desk.echo.done().contains(&"was given up".into()));
    assert!(!two.is_finished());
    desk.echo.go.store(true, Ordering::SeqCst);
    assert_eq!(text(&two.join().unwrap()), "done");
}

/// One pane can't take what the others need.
#[test]
fn a_pane_runs_so_many_calls_at_once() {
    let desk = Desk::new();
    let calls: Vec<_> = (0..32).map(|id| desk.one.calls(id, "echo_hold", json!({}))).collect();
    eventually("all began", || desk.echo.done().len() == 32);
    let refused = desk.one.text("echo_say", json!({"text": "one more"}));
    assert!(refused.starts_with("Too many of your calls run at once"), "{refused}");
    assert_eq!(desk.one.ask(1, "ping", json!({})).status, 200);
    assert_eq!(desk.two.text("echo_say", json!({"text": "hello"})), "hello");
    desk.echo.go.store(true, Ordering::SeqCst);
    for call in calls {
        assert_eq!(text(&call.join().unwrap()), "done");
    }
    assert_eq!(desk.one.text("echo_say", json!({"text": "one more"})), "one more");
}

#[test]
fn a_tool_with_a_bug_ends_its_own_call_alone() {
    let desk = Desk::new();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let said = desk.one.call(1, "echo_say", json!({"text": "break"})).json();
    std::panic::set_hook(hook);
    assert_eq!(said["result"]["isError"], true);
    let text = said["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("echo_say broke off inside Overterm"), "{text}");
    assert_eq!(desk.one.text("echo_say", json!({"text": "hello"})), "hello");
}

/// What a tool waits for ends with its call.
#[test]
fn a_tool_can_wait_and_hear_that_it_is_given_up() {
    let hooks = Arc::new(AtomicUsize::new(0));
    let count = hooks.clone();
    let wait = Tool::reads("echo_wait", "Waits.", schema(&["for"], &[]), move |call| {
        let count = count.clone();
        let _ends = call.on_cancel(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        if call.text("for").is_some() {
            return Ok(Answer::text(call.wait(std::future::ready("came"))?));
        }
        call.wait(std::future::pending::<()>())?;
        Ok(Answer::text("never"))
    });
    let folder = tempfile::tempdir().unwrap();
    let options = Options { folder: folder.path().to_owned(), version: "1".into() };
    let feature = Feature::new("Waits", || true, "").tool(wait);
    let bridge = Bridge::new(options, vec![feature], Arc::new(Window::default())).unwrap();
    let agent = Agent::new(&bridge, "one");
    assert_eq!(agent.text("echo_wait", json!({"for": "it"})), "came");
    let call = agent.calls(1, "echo_wait", json!({}));
    eventually("it runs", || bridge.calls("one").len() == 2);
    // It may not have come as far as its call yet.
    while !call.is_finished() {
        agent.tells("notifications/cancelled", json!({"requestId": 1}));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(call.join().unwrap().status, 202);
    eventually("it heard", || hooks.load(Ordering::SeqCst) == 1);
}
