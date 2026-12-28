//! Prompts that wait for an agent, whose hooks the test posts: it knows then when a turn is
//! over, and nobody has to be quick.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_agents::attention::Source;
use overterm_agents::brief::Brief;
use overterm_agents::queue::{Now, Queue};
use overterm_window::commands::{NewClaudeTab, QueuePrompt};

use super::again::{opened, quits, runs};
use super::starting::{Rig, zsh};
use super::*;

/// It writes down each line that is sent to it, until one says that it may leave.
const AGENT: &str = r#"#!/bin/sh
env > ~/claude.making
mv ~/claude.making ~/claude.env
echo ready
while read -r line; do
  printf '%s\n' "$line" >> ~/claude.said
  [ "$line" = leave ] && exit
done
"#;

fn with_agent(cx: &mut TestAppContext) -> Rig {
    let rig = Rig::new(zsh(), "{}", "", cx);
    std::fs::write(rig.home.join("bin/claude"), AGENT).unwrap();
    rig.does(NewClaudeTab, cx);
    is_there(&rig, cx);
    until(cx, "it was given its way", |_| rig.home.join("claude.env").exists());
    rig
}

/// The window knows that one runs in front.
fn is_there(rig: &Rig, cx: &mut TestAppContext) {
    runs(rig, cx);
    until(cx, "an agent is there", |cx| {
        let is_there = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            it.has_agent(it.tabs().selected().unwrap().focused)
        };
        rig.window.update(cx, is_there).unwrap()
    });
}

/// Where the hooks of the agent that began last post, and its pane's token.
fn way(rig: &Rig) -> (String, String) {
    let all = std::fs::read_to_string(rig.home.join("claude.env")).unwrap();
    let named = |name: &str| {
        all.lines().find_map(|it| it.strip_prefix(name)?.strip_prefix('=')).unwrap().to_owned()
    };
    (named("OVERTERM_HOOK_URL"), named("OVERTERM_MCP_TOKEN"))
}

/// What one of its hooks posts.
fn posts(rig: &Rig, event: Value) {
    let (address, key) = way(rig);
    let back = sends(&address, Some(&key), event);
    assert!(back.starts_with("HTTP/1.1 2"), "{back}");
}

fn sends(address: &str, key: Option<&str>, event: Value) -> String {
    let (host, path) = address["http://".len()..].split_once('/').unwrap();
    let body = event.to_string();
    let key = key.map(|it| format!("Authorization: Bearer {it}\r\n")).unwrap_or_default();
    let mut stream = TcpStream::connect(host).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let head = format!(
        "POST /{path} HTTP/1.1\r\nHost: {host}\r\n{key}Content-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all((head + &body).as_bytes()).unwrap();
    let mut back = String::new();
    let _ = stream.read_to_string(&mut back);
    back
}

fn begins(rig: &Rig) {
    posts(rig, json!({"hook_event_name": "UserPromptSubmit"}));
}

fn ends(rig: &Rig) {
    posts(rig, json!({"hook_event_name": "Stop", "last_assistant_message": "Done."}));
}

/// By the pane's own command and its sheet.
fn queues(rig: &Rig, prompt: &str, cx: &mut TestAppContext) {
    rig.does(QueuePrompt, cx);
    assert!(has_sheet(rig, cx));
    let mut inside = rig.inside(cx);
    inside.simulate_input(prompt);
    inside.simulate_keystrokes("enter escape");
    cx.run_until_parked();
    assert!(!has_sheet(rig, cx));
}

fn has_sheet(rig: &Rig, cx: &mut TestAppContext) -> bool {
    rig.window.update(cx, |it, _, _| it.has_sheet()).unwrap()
}

/// The word in the pane's bar, and why nothing goes.
fn word(rig: &Rig, cx: &mut TestAppContext) -> Option<(String, String)> {
    let pane = rig.front(cx);
    let word = rig.editing.agents.read_with(cx, |it, cx| it.prompts().read(cx).says_of(&pane));
    word.map(|it| (it.word.to_string(), it.says.to_string()))
}

fn says(rig: &Rig, part: &str, cx: &mut TestAppContext) {
    until(cx, part, |cx| word(rig, cx).is_some_and(|it| it.1.contains(part)));
}

fn said(rig: &Rig) -> String {
    std::fs::read_to_string(rig.home.join("claude.said")).unwrap_or_default()
}

/// Long enough for whatever would be sent.
fn waits(cx: &mut TestAppContext) {
    for _ in 0..50 {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[gpui::test]
fn each_goes_when_the_turn_before_it_is_over(cx: &mut TestAppContext) {
    let rig = with_agent(cx);
    queues(&rig, "write the tests", cx);
    queues(&rig, "now the docs", cx);
    assert_eq!(word(&rig, cx).unwrap().0, "2 queued");
    // Nobody knows yet whether it is at work.
    says(&rig, "waits for the agent's hooks", cx);
    begins(&rig);
    says(&rig, "waits for the turn to end", cx);
    waits(cx);
    assert_eq!(said(&rig), "");
    ends(&rig);
    until(cx, "the first is sent", |_| said(&rig) == "write the tests\n");
    says(&rig, "waits for the last one to start", cx);
    assert_eq!(word(&rig, cx).unwrap().0, "1 queued");
    waits(cx);
    assert_eq!(said(&rig), "write the tests\n");
    begins(&rig);
    ends(&rig);
    until(cx, "the second is sent", |_| said(&rig) == "write the tests\nnow the docs\n");
    until(cx, "nothing waits", |cx| word(&rig, cx).is_none());
}

/// Else any program on this computer could have it sent.
#[gpui::test]
fn only_its_own_hooks_say_that_a_turn_is_over(cx: &mut TestAppContext) {
    let rig = with_agent(cx);
    let (address, key) = way(&rig);
    std::fs::remove_file(rig.home.join("claude.env")).unwrap();
    rig.does(NewClaudeTab, cx);
    is_there(&rig, cx);
    until(cx, "the other has its way", |_| rig.home.join("claude.env").exists());
    let (others, others_key) = way(&rig);
    assert!(address != others && key != others_key);
    queues(&rig, "go on", cx);
    begins(&rig);
    says(&rig, "waits for the turn to end", cx);

    let stop = || json!({"hook_event_name": "Stop", "last_assistant_message": "Done."});
    let tries = [(&others, None), (&others, Some("a guess")), (&others, Some(&*key))];
    for (address, key) in tries.into_iter().chain([(&address, Some(&*others_key))]) {
        let back = sends(address, key, stop());
        assert!(back.starts_with("HTTP/1.1 401"), "{back}");
    }
    // The other agent's turn is its own.
    let back = sends(&address, Some(&key), stop());
    assert!(back.starts_with("HTTP/1.1 2"), "{back}");
    waits(cx);
    assert_eq!(said(&rig), "");
    says(&rig, "waits for the turn to end", cx);
    ends(&rig);
    until(cx, "it is sent", |_| said(&rig) == "go on\n");
}

#[gpui::test]
fn nothing_goes_while_it_asks(cx: &mut TestAppContext) {
    let rig = with_agent(cx);
    queues(&rig, "go on", cx);
    let asks = json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
        "tool_input": {"command": "make deploy"}});
    let tab = rig.window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();
    let told = |cx: &mut TestAppContext| {
        let told = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            it.attention(tab)?.standing(Source::Hook).map(|it| it.0.to_owned())
        };
        rig.window.update(cx, told).unwrap()
    };
    // Who looks at the tab sees it there.
    rig.does(NewTab, cx);
    posts(&rig, asks);
    until(cx, "its tab says so", |cx| told(cx).is_some());
    assert_eq!(told(cx).as_deref(), Some("Claude asks to run Bash: make deploy"));
    rig.window.update(cx, |it, window, cx| it.go_to(tab, window, cx)).unwrap();
    says(&rig, "the agent asks you something", cx);
    waits(cx);
    assert_eq!(said(&rig), "");
    ends(&rig);
    until(cx, "it is sent", |_| said(&rig) == "go on\n");
    assert_eq!(told(cx), None);
}

/// They were for the one that has ended, and never for a shell.
#[gpui::test]
fn what_is_left_waits_for_the_person(cx: &mut TestAppContext) {
    let rig = with_agent(cx);
    begins(&rig);
    queues(&rig, "rm -r everything", cx);
    says(&rig, "waits for the turn to end", cx);
    let mut inside = rig.inside(cx);
    inside.simulate_input("leave");
    inside.simulate_keystrokes("enter");
    says(&rig, "paused", cx);
    assert_eq!(word(&rig, cx).unwrap().0, "1 queued, paused");
    rig.ready(cx);
    // There is nobody to queue one for, and what waits can still be looked at.
    rig.does(QueuePrompt, cx);
    assert!(!has_sheet(&rig, cx));
    rig.presses_the_word(cx);
    assert!(has_sheet(&rig, cx));
    waits(cx);
    let text = rig.front(cx).read_with(cx, |it, _| it.text());
    assert!(!text.contains("rm -r"), "{text}");
}

/// One with a time comes back; whether it may go is another's to say.
#[gpui::test]
fn one_with_a_time_is_kept(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    rig.does(NewClaudeTab, cx);
    is_there(&rig, cx);
    runs(&rig, cx);
    queues(&rig, "without a time", cx);
    queues(&rig, "every morning", cx);
    let pane = rig.front(cx).entity_id();
    let later = Timestamp::now() + jiff::SignedDuration::from_hours(20);
    let prompts = rig.editing.agents.read_with(cx, |it, _| it.prompts().clone());
    let gives = |it: &mut Queue| {
        let now = Now { clock: Timestamp::now(), at: Instant::now() };
        it.due(it.prompts()[1].id, Some(later), true, now, &TimeZone::system());
    };
    prompts.update(cx, |it, cx| it.change(pane, gives, cx));
    says(&rig, "waits for the agent's hooks", cx);
    let kept = quits(&rig, cx).tabs.remove(1).pane_prompts.unwrap().remove(0).unwrap();
    assert_eq!(kept["prompts"][0]["text"], "every morning");
    assert_eq!(kept["prompts"].as_array().unwrap().len(), 1);

    // Its agent goes on there, so that it is that one's still.
    let rig = opened(&root, cx);
    until(cx, "it waits again", |cx| word(&rig, cx).is_some());
    let word = word(&rig, cx).unwrap().0;
    assert!(word.starts_with("1 queued, next "), "{word}");
}

/// What is handed to an agent goes the way of the prompts while that is at work, and at once
/// where it isn't.
#[gpui::test]
fn what_is_asked_of_one_at_work_waits_for_its_turn(cx: &mut TestAppContext) {
    let rig = with_agent(cx);
    let asks = |text: &str, cx: &mut TestAppContext| {
        let brief = Brief { text: text.into(), is_made: true, ..Brief::default() };
        rig.window.update(cx, |it, window, cx| it.ask_agent(brief, window, cx)).unwrap();
        assert!(has_sheet(&rig, cx));
        rig.inside(cx).simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(!has_sheet(&rig, cx));
    };
    let corner = |cx: &mut TestAppContext| {
        rig.window.update(cx, |it, _, _| it.corner_words()).unwrap().unwrap_or_default()
    };
    begins(&rig);
    let pane = rig.front(cx);
    until(cx, "it is at work", |cx| {
        rig.editing.agents.read_with(cx, |it, cx| it.prompts().read(cx).works(&pane))
    });
    asks("why is it red", cx);
    assert_eq!(word(&rig, cx).unwrap().0, "1 queued");
    assert!(corner(cx).contains("once its turn is over"), "{}", corner(cx));
    waits(cx);
    assert_eq!(said(&rig), "");
    ends(&rig);
    until(cx, "it goes", |_| said(&rig) == "why is it red\n");
    waits(cx);
    asks("and this", cx);
    until(cx, "it goes at once", |_| said(&rig) == "why is it red\nand this\n");

    // No more are held than so many: that is said, and the text isn't lost.
    begins(&rig);
    until(cx, "it is at work again", |cx| {
        rig.editing.agents.read_with(cx, |it, cx| it.prompts().read(cx).works(&pane))
    });
    let fills = |it: &mut crate::prompts::Prompts, cx: &mut Context<crate::prompts::Prompts>| {
        while it.adds(&pane, "another", cx) {}
    };
    let prompts = rig.editing.agents.read_with(cx, |it, _| it.prompts().clone());
    prompts.update(cx, fills);
    asks("one too many", cx);
    let asked = rig.window.update(cx, |it, _, _| it.question().cloned()).unwrap().unwrap();
    assert!(asked.words.contains("wait for it already"), "{}", asked.words);
}
