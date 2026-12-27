//! What Claude Code's hooks say, and what becomes of it.

use std::time::{Duration, Instant};

use overterm_agents::attention::{Attention, Event as Heard, Listening, Mark};
use overterm_agents::hooks::{Agent, Event, Phase, Tool, settings};
use proptest::prelude::*;
use serde_json::{Value, json};

fn read(posted: Value) -> Option<Event> {
    Event::read(posted.to_string().as_bytes())
}

fn bash(on: &str) -> Tool {
    Tool { name: "Bash".into(), on: Some(on.into()) }
}

fn asks(input: Value) -> Tool {
    let event = json!({
        "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": input,
    });
    let Some(Event::Asks(tool)) = read(event) else { panic!("{input}") };
    tool
}

#[test]
fn each_of_its_events_is_read() {
    let input = json!({"command": "npm test", "description": "Run the tests"});
    for (posted, event) in [
        (json!({"hook_event_name": "UserPromptSubmit", "prompt": "do it"}), Event::TurnBegan),
        (
            json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": input}),
            Event::ToolRuns(bash("npm test")),
        ),
        (
            json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": input}),
            Event::Asks(bash("npm test")),
        ),
        (
            json!({"hook_event_name": "PermissionRequest", "tool_name": "mcp__db__run"}),
            Event::Asks(Tool { name: "mcp__db__run".into(), on: None }),
        ),
        (
            json!({
                "hook_event_name": "Notification", "message": "Claude needs your permission",
                "notification_type": "permission_prompt",
            }),
            Event::Waits { is_asking: true, words: "Claude needs your permission".into() },
        ),
        (
            json!({
                "hook_event_name": "Notification", "message": "Claude is waiting for your input",
                "notification_type": "idle_prompt",
            }),
            Event::Waits { is_asking: false, words: "Claude is waiting for your input".into() },
        ),
        (
            json!({"hook_event_name": "Stop", "last_assistant_message": "\n \nAll pass.\nMore"}),
            Event::TurnEnded(Some("All pass.".into())),
        ),
        (json!({"hook_event_name": "Stop"}), Event::TurnEnded(None)),
    ] {
        assert_eq!(read(posted.clone()), Some(event), "{posted}");
    }
    for posted in [
        json!({"hook_event_name": "SessionStart", "source": "startup"}),
        json!({"hook_event_name": "Notification", "notification_type": "auth_success"}),
        json!({"hook_event_name": "PreToolUse"}),
        json!({}),
        json!([]),
    ] {
        assert_eq!(read(posted.clone()), None, "{posted}");
    }
    assert_eq!(Event::read(b"not json"), None);
    let much = json!({"hook_event_name": "UserPromptSubmit", "prompt": "x".repeat(1 << 20)});
    assert_eq!(read(much), None);
}

#[test]
fn a_tool_is_said_by_what_it_acts_on_without_its_passwords() {
    for (input, on) in [
        (json!({"command": "mysql -pmade-up-pw shop"}), Some("mysql -p•••••• shop")),
        (
            json!({"command": "login --password \\\n  made-up-pw"}),
            Some(r"login --password \ ••••••"),
        ),
        (json!({"url": "https://me:made-up-pw@x.test/a"}), Some("https://me:••••••@x.test/a")),
        (json!({"file_path": "/repo/App.rs", "old_string": "made-up-pw"}), Some("/repo/App.rs")),
        (json!({"command": "", "pattern": "TODO"}), Some("TODO")),
        (json!({"prompt": "a long one"}), None),
        (json!({"command": 5}), None),
    ] {
        assert_eq!(asks(input.clone()).on.as_deref(), on, "{input}");
    }
    let long = asks(json!({"command": "é".repeat(500)})).on.unwrap();
    assert_eq!((long.chars().count(), long.ends_with("é…")), (200, true));
    // A token that the cut goes through is one all the same.
    let token = format!("{} ghp_abcdefghijklmnopqrstuvwxyz0123", "x".repeat(185));
    assert!(!asks(json!({"command": token})).on.unwrap().contains("abcdef"));
}

#[test]
fn a_pane_goes_from_one_to_the_next() {
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let waits = |is_asking, words: &str| Event::Waits { is_asking, words: words.into() };
    let mut agent = Agent::after(None, Event::TurnBegan, start);
    assert_eq!((agent.phase, agent.asks("Claude")), (Phase::Working, None));

    agent = Agent::after(Some(agent), Event::Asks(bash("rm -rf build")), at(5));
    agent = Agent::after(Some(agent), waits(true, "Claude needs your permission"), at(6));
    assert_eq!((agent.phase, agent.since), (Phase::Asking, at(5)));
    let words = "Claude Code asks to run Bash: rm -rf build";
    assert_eq!(agent.asks("Claude Code").as_deref(), Some(words), "the request named the tool");

    agent = Agent::after(Some(agent), Event::ToolRuns(bash("rm -rf build")), at(9));
    assert_eq!((agent.phase, agent.since), (Phase::Working, at(9)));
    agent = Agent::after(Some(agent), Event::TurnEnded(Some("Done.".into())), at(20));
    agent = Agent::after(Some(agent), waits(false, ""), at(80));
    assert_eq!((agent.phase, agent.since), (Phase::Idle, at(20)));
    assert_eq!(agent.words.as_deref(), Some("Done."));
    // A question of its next turn isn't about the last one's tool.
    let last = Agent { tool: Some(bash("ls")), ..agent.clone() };
    let asked = Agent::after(Some(last), waits(true, "Which one?"), at(90));
    assert_eq!(asked.asks("Claude").as_deref(), Some("Which one?"));
    let asked = Agent::after(None, waits(true, ""), at(90));
    assert_eq!(asked.asks("Claude").as_deref(), Some("Claude asks for permission"));
}

#[test]
fn its_tab_is_marked_while_it_asks() {
    let now = Instant::now();
    let mut tab = Attention::default();
    let asks = Agent::after(None, Event::Asks(bash("make deploy")), now);
    assert!(asks.tell(&mut tab, "Claude", false, now));
    assert_eq!(tab.words(), Some("Claude asks to run Bash: make deploy"));
    let works = Agent::after(Some(asks.clone()), Event::ToolRuns(bash("make deploy")), now);
    assert!(!works.tell(&mut tab, "Claude", false, now));
    assert!(!tab.needs_you());

    // Its terminal has said it already: better words, and nobody is told again.
    let body = "needs your permission".into();
    let heard = Heard::Notification { title: "Claude Code".into(), body };
    assert!(tab.hear(heard, Listening::new(false), now));
    asks.tell(&mut tab, "Claude", false, now);
    assert_eq!(tab.mark(), Mark::Waiting);
    assert_eq!(tab.words(), Some("Claude asks to run Bash: make deploy"));
}

#[test]
fn its_settings_hold_no_key_and_never_hold_it_up() {
    let text = settings(false).unwrap();
    let hooks = serde_json::from_str::<Value>(&text).unwrap()["hooks"].as_object().unwrap().clone();
    let events = ["Notification", "PermissionRequest", "PreToolUse", "Stop", "UserPromptSubmit"];
    assert_eq!(hooks.keys().collect::<Vec<_>>(), events);
    for (event, entries) in &hooks {
        let hook = &entries[0]["hooks"][0];
        assert_eq!(hook["async"], true, "{event}");
        assert_eq!(
            entries[0].get("matcher").is_some(),
            event.contains("Tool") || event == "PermissionRequest"
        );
        let line = hook["command"].as_str().unwrap();
        assert!(line.ends_with("; exit 0"), "2 would forbid the tool");
        assert!(!line.contains("Bearer $"), "no argument of curl's");
        assert!(!line.contains("  "), "one line: {line}");
    }
    assert_eq!(settings(true), None);
}

proptest! {
    /// Whatever is posted, and in whatever shape its fields are.
    #[test]
    fn anything_may_be_posted(
        event in prop::sample::select(&["PreToolUse", "Stop", "Notification", ""][..]),
        text in ".{0,40}",
        number in any::<i64>(),
    ) {
        for value in [json!(text), json!(number), json!([text]), json!({"command": text})] {
            read(json!({
                "hook_event_name": event, "tool_name": value, "tool_input": value,
                "message": value, "last_assistant_message": value, "notification_type": value,
            }));
        }
        Event::read(text.as_bytes());
    }
}
