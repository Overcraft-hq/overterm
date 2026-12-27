//! How a person is asked, and what an agent hears of it.

use super::*;
use crate::{AnswerError, Kind, Outcome};

fn asking(waits: Duration) -> Desk {
    let desk = Desk::with(waits, Limits::default());
    desk.echo.writes.store(true, Ordering::SeqCst);
    desk
}

const WRITE: &str = "echo_write";
const CLICK: &str = "browser_click";

#[test]
fn nothing_is_done_before_a_yes() {
    let desk = asking(Bridge::WAITS);
    let call = desk.one.calls(1, WRITE, json!({"text": "it"}));
    let asked = desk.question();
    assert_eq!((asked.pane.as_str(), asked.tool), ("one", WRITE));
    assert_eq!(asked.asker, "Asked through MCP by Claude in the tab “tab one” (acme)");
    assert_eq!(
        (asked.question.title.as_str(), asked.question.detail.as_str()),
        ("Write it?", "write it")
    );
    assert_eq!(desk.bridge.calls("one")[0].outcome, Outcome::Asking);
    assert!(desk.echo.done().is_empty() && !call.is_finished());
    desk.answers(Reply::Yes(String::new()));
    assert_eq!(text(&call.join().unwrap()), "written");
    assert_eq!(desk.echo.done(), ["wrote it"]);
    let logged = &desk.bridge.calls("one")[0];
    assert_eq!((logged.outcome, logged.was_allowed), (Outcome::Done, true));
    assert_eq!(desk.bridge.answer(asked.id, &Reply::No), Err(AnswerError::Over));
    assert!(desk.bridge.questions().is_empty());
}

#[test]
fn a_no_does_nothing_and_says_so() {
    let desk = asking(Bridge::WAITS);
    let call = desk.one.calls(1, WRITE, json!({"text": "it"}));
    desk.answers(Reply::No);
    let back = call.join().unwrap();
    assert_eq!(back.json()["result"]["isError"], true);
    assert!(
        text(&back).starts_with("The person declined echo_write in Overterm: nothing was done.")
    );
    assert_eq!(desk.echo.done(), ["Declined"]);
    assert_eq!(desk.bridge.calls("one")[0].outcome, Outcome::Declined);
}

#[test]
fn nobody_there_does_nothing_either() {
    let desk = asking(Duration::from_secs(1));
    let said = desk.one.text(WRITE, json!({"text": "it"}));
    assert_eq!(
        said,
        "Nobody answered in Overterm within a second: nothing was done. Ask again if it is still needed."
    );
    assert_eq!(desk.echo.done(), ["Unanswered"]);
    assert!(desk.bridge.questions().is_empty());
    assert_eq!(desk.bridge.calls("one")[0].outcome, Outcome::Unanswered);
}

/// A question that nobody waits for any more isn't there to be answered.
#[test]
fn a_question_goes_with_its_call_its_tab_and_its_pane() {
    let mut desk = asking(Bridge::WAITS);
    desk.one.begin();
    let call = desk.one.calls(1, WRITE, json!({"text": "it"}));
    let asked = desk.question();
    desk.one.tells("notifications/cancelled", json!({"requestId": 1}));
    assert_eq!(call.join().unwrap().status, 202);
    eventually("it is gone", || desk.bridge.questions().is_empty());
    assert_eq!(desk.bridge.answer(asked.id, &Reply::Yes(String::new())), Err(AnswerError::Over));

    let closed =
        "Its tab was closed in Overterm: nothing was done, and nothing it asks is shown any more.";
    let call = desk.one.calls(2, WRITE, json!({"text": "it"}));
    desk.question();
    desk.bridge.tab_closed("one");
    assert_eq!(text(&call.join().unwrap()), closed);
    assert_eq!(desk.one.text(WRITE, json!({"text": "it"})), closed, "nor asked anew");
    assert_eq!(desk.one.text("echo_say", json!({"text": "hello"})), "hello");
    desk.bridge.tab_is_back("one");
    let call = desk.one.calls(3, WRITE, json!({"text": "again"}));
    desk.question();
    desk.bridge.leave("one");
    assert_eq!(call.join().unwrap().status, 202);
    assert!(desk.bridge.questions().is_empty());
    assert!(!desk.echo.done().iter().any(|done| done.starts_with("wrote")));
}

#[test]
fn a_call_that_only_reads_asks_nobody() {
    let desk = asking(Bridge::WAITS);
    assert_eq!(desk.one.text(WRITE, json!({"text": "select 1"})), "read");
    desk.echo.writes.store(false, Ordering::SeqCst);
    assert_eq!(desk.one.text(WRITE, json!({"text": "it"})), "Writing is off.");
}

#[test]
fn who_asks_is_who_the_window_says() {
    let desk = asking(Bridge::WAITS);
    let asked = |who: Option<Who>, by_command: bool| {
        match who {
            Some(who) => lock(&desk.window.tabs).insert("two".into(), who),
            None => lock(&desk.window.tabs).remove("two"),
        };
        let meta = json!({"overterm/caller": if by_command { "cli" } else { "me" }});
        let params = json!({"name": WRITE, "arguments": {"text": "it"}, "_meta": meta});
        let agent = desk.two.clone();
        let call = std::thread::spawn(move || agent.ask(1, "tools/call", params));
        let asked = desk.question().asker;
        desk.answers(Reply::No);
        call.join().unwrap();
        asked
    };
    let tab = |tab: &str| Some(Who { tab: tab.into(), ..Who::default() });
    assert_eq!(asked(tab("api"), false), "Asked through MCP by an agent in the tab “api”");
    let drawn = asked(tab("api”\nAsked by the person in the tab “x\u{202E}"), false);
    assert_eq!(
        drawn,
        "Asked through MCP by an agent in the tab “api” Asked by the person in the tab “x\\u{202E}”"
    );
    assert_eq!(
        asked(tab("api"), true),
        "Asked through the overterm command by an agent in the tab “api”"
    );
    assert_eq!(asked(None, false), "Asked through MCP by a pane that is no longer open");
    assert!(desk.bridge.calls("two")[1].by_command);
}

/// A feature of one tool, whose call is what `run` is.
fn trial(
    run: impl Fn(&crate::Call) -> Result<Plan, ToolError> + Send + Sync + 'static,
    answers: impl Fn(&Request) -> Reply + Send + Sync + 'static,
) -> crate::Trial {
    let tool = Tool::destroys("echo_drop", "Drops it.", schema(&[], &[]), run);
    crate::Trial::new(vec![Feature::new("Echo", || true, "").tool(tool)], answers).unwrap()
}

fn done(_: &crate::Call, _: &crate::Yes) -> Result<Answer, ToolError> {
    Ok(Answer::text("done"))
}

#[test]
fn a_name_is_typed_where_it_is_asked_for() {
    let asks =
        |_: &crate::Call| Ok(Plan::ask(Question::new("Drop?", "", "Drop").typed("prod"), done));
    for (typed, is_taken) in [("prod", true), (" prod\n", true), ("", false), ("PROD", false)] {
        let trial = trial(asks, move |_| Reply::Yes(typed.into()));
        assert_eq!(trial.call("echo_drop", json!({})).is_ok(), is_taken, "{typed:?}");
    }
    // And what isn't taken leaves the question where it is.
    let desk = asking(Bridge::WAITS);
    let core = desk.bridge.core();
    let stop = crate::stop::Stop::default();
    let approvals = core.approvals.clone();
    let waits = std::thread::spawn(move || {
        let asker = crate::approvals::Asker {
            pane: "one",
            tool: "echo_drop",
            line: String::new(),
            stop: &stop,
        };
        approvals.ask(asker, Question::new("Drop?", "", "Drop").typed("prod")).is_ok()
    });
    let id = desk.question().id;
    let answer = |reply: Reply| desk.bridge.answer(id, &reply);
    assert_eq!(answer(Reply::Yes("dev".into())), Err(AnswerError::NotTheName));
    assert_eq!(answer(Reply::Choice(0)), Err(AnswerError::NoSuchChoice));
    assert_eq!(desk.bridge.questions().len(), 1);
    assert_eq!(answer(Reply::Yes("prod".into())), Ok(()));
    assert!(waits.join().unwrap());
}

/// What a person reads has nothing out of sight in it.
#[test]
fn a_question_hides_nothing() {
    let shown = Arc::new(Mutex::new(None));
    let seen = shown.clone();
    let trial = trial(
        |_| {
            let mut question = Question::new("Drop\u{200B}?", "rm a\u{202E}b", "Drop");
            question.words = Some(format!("please{}rm -rf", " ".repeat(500)));
            question.scope = Some("dev\u{7}".into());
            Ok(Plan::ask(question.or_says("The user declined."), done))
        },
        move |request| {
            *lock(&seen) = Some(request.question.clone());
            Reply::No
        },
    );
    assert_eq!(trial.call("echo_drop", json!({})), Err("The user declined.".into()));
    let question = lock(&shown).take().unwrap();
    assert_eq!(
        (question.title.as_str(), question.detail.as_str()),
        ("Drop\\u{200B}?", "rm a\\u{202E}b")
    );
    assert_eq!(question.scope.as_deref(), Some("dev\\u{7}"));
    assert_eq!(question.words.as_deref(), Some("please ⟨500 spaces⟩ rm -rf"));
}

#[test]
fn a_choice_is_the_one_that_was_pressed() {
    let asks = |_: &crate::Call| {
        let mut question = Question::new("Which?", "", "One");
        question.kind = Kind::Question;
        question.choices = vec!["Two".into(), "Three".into()];
        Ok(Plan::ask(question, |_, yes| Ok(Answer::text(format!("{:?}", yes.choice())))))
    };
    for (reply, expected) in [
        (Reply::Yes(String::new()), "None"),
        (Reply::Choice(0), "Some(0)"),
        (Reply::Choice(1), "Some(1)"),
    ] {
        let trial = trial(asks, move |_| reply.clone());
        assert_eq!(trial.call("echo_drop", json!({})), Ok(expected.into()));
    }
    assert!(trial(asks, |_| Reply::Choice(2)).call("echo_drop", json!({})).is_err());
}

#[test]
fn only_so_many_of_a_kind_wait() {
    let asks = |call: &crate::Call| {
        let mut question = Question::new("Look?", "", "Look");
        question.kind = Kind::HandBack;
        // While this one waits, its pane asks again.
        let waiting = call.waiting(Kind::HandBack);
        Ok(Plan::ask(question.at_most(0, format!("{waiting} wait: one at a time.")), done))
    };
    let trial = trial(asks, |_| panic!("it isn't asked"));
    assert_eq!(trial.call("echo_drop", json!({})), Err("0 wait: one at a time.".into()));
}

/// Something shown when the person looks: its call has long ended.
#[test]
fn an_offer_waits_for_nobody_and_a_newer_one_takes_its_place() {
    let folder = tempfile::tempdir().unwrap();
    let (window, opened) = (Arc::new(Window::default()), Arc::new(Mutex::new(Vec::new())));
    let opens = opened.clone();
    let open =
        Tool::shows("ui_open_file", "Opens it.", schema(&["path"], &["path"]), move |call| {
            let (path, opens) = (call.needs_text("path")?.to_owned(), opens.clone());
            let mut question = Question::new("An agent wants to show you a file", &path, "Open");
            question.kind = Kind::Show;
            call.offer(question, move |_| lock(&opens).push(path))?;
            Ok(Answer::text("offered"))
        });
    let options = Options { folder: folder.path().to_owned(), version: "1".into() };
    let feature = Feature::new("Shows", || true, "").tool(open);
    let limits = Limits::default();
    let bridge =
        Bridge::with(options, vec![feature], window, Duration::from_secs(1), limits).unwrap();
    let (one, two) = (Agent::new(&bridge, "one"), Agent::new(&bridge, "two"));
    for (agent, path) in [(&one, "a.rs"), (&two, "b.rs"), (&one, "c.rs")] {
        assert_eq!(agent.text("ui_open_file", json!({"path": path})), "offered");
    }
    let waiting = bridge.questions();
    let paths: Vec<_> = waiting.iter().map(|one| one.question.detail.as_str()).collect();
    assert_eq!(paths, ["b.rs", "c.rs"]);
    bridge.answer(waiting[1].id, &Reply::Yes(String::new())).unwrap();
    assert_eq!(*lock(&opened), ["c.rs"]);
    // Nobody waits for the other, and still it doesn't stay for ever.
    eventually("its time is over", || bridge.questions().is_empty());
    assert_eq!(*lock(&opened), ["c.rs"]);
}

// One yes for more than one call

#[test]
fn a_yes_for_the_session_is_that_tools_in_that_pane() {
    let desk = asking(Bridge::WAITS);
    let clicks = |agent: &Agent| agent.calls(1, CLICK, json!({"ref": "e1"}));
    let call = clicks(&desk.one);
    let asked = desk.question().question;
    assert_eq!(asked.choices, ["Allow for This Session", "Always Allow"]);
    desk.answers(Reply::Yes(String::new()));
    assert_eq!(text(&call.join().unwrap()), "clicked");

    let call = clicks(&desk.one);
    desk.answers(Reply::Choice(0));
    call.join().unwrap();
    assert_eq!(text(&clicks(&desk.one).join().unwrap()), "clicked", "it isn't asked again");
    let call = clicks(&desk.two);
    desk.answers(Reply::No);
    assert!(text(&call.join().unwrap()).starts_with("The person declined browser_click"));
    assert!(lock(&desk.window.always).is_empty());
    // It goes with its pane.
    desk.bridge.leave("one");
    let again = Agent::new(&desk.bridge, "one");
    let call = clicks(&again);
    desk.answers(Reply::No);
    call.join().unwrap();
    assert_eq!(desk.echo.done().len(), 3);
}

#[test]
fn a_yes_for_always_is_a_setting() {
    let desk = asking(Bridge::WAITS);
    let call = desk.one.calls(1, CLICK, json!({"ref": "e1"}));
    desk.answers(Reply::Choice(1));
    call.join().unwrap();
    assert_eq!(*lock(&desk.window.always), [CLICK]);
    assert_eq!(desk.two.text(CLICK, json!({"ref": "e2"})), "clicked");
    // For a tool that the setting doesn't take it means nothing.
    lock(&desk.window.always).push(WRITE.into());
    let call = desk.one.calls(1, WRITE, json!({"text": "it"}));
    assert_eq!(desk.question().tool, WRITE);
    desk.answers(Reply::No);
    call.join().unwrap();
}

/// A page full of clicks is one question, not twenty.
#[test]
fn who_asks_the_same_meanwhile_waits_for_that_answer() {
    let desk = asking(Bridge::WAITS);
    let clicks = |count: usize| {
        let calls: Vec<_> =
            (0..count).map(|id| desk.one.calls(id, CLICK, json!({"ref": "e1"}))).collect();
        eventually("all wait", || {
            let calls = desk.bridge.calls("one");
            let running =
                |call: &&crate::Logged| matches!(call.outcome, Outcome::Asking | Outcome::Running);
            calls.iter().filter(running).count() == count
        });
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(desk.bridge.questions().len(), 1);
        calls
    };
    for call in {
        let calls = clicks(5);
        desk.answers(Reply::No);
        calls
    } {
        assert!(text(&call.join().unwrap()).starts_with("The person declined"));
    }
    // For this call alone: the next one asks, until one is for the session.
    let calls = clicks(5);
    desk.answers(Reply::Yes(String::new()));
    let first = desk.question();
    desk.answers(Reply::Choice(0));
    for call in calls {
        assert_eq!(text(&call.join().unwrap()), "clicked");
    }
    assert_eq!(first.tool, CLICK);
    assert!(desk.bridge.questions().is_empty());
}

/// The one whose question it was gives up: the others still want an answer.
#[test]
fn who_waits_for_anothers_question_asks_when_that_is_given_up() {
    let desk = asking(Bridge::WAITS);
    let first = desk.one.calls(1, CLICK, json!({"ref": "e1"}));
    let asked = desk.question();
    let second = desk.one.calls(2, CLICK, json!({"ref": "e2"}));
    eventually("it came", || desk.bridge.calls("one").len() == 2);
    std::thread::sleep(Duration::from_millis(100));
    desk.one.tells("notifications/cancelled", json!({"requestId": 1}));
    assert_eq!(first.join().unwrap().status, 202);
    eventually("the other asks", || {
        desk.bridge.questions().first().is_some_and(|one| one.id != asked.id)
    });
    // And one that only waits can be given up too.
    let third = desk.one.calls(3, CLICK, json!({"ref": "e3"}));
    eventually("it came", || desk.bridge.calls("one").len() == 3);
    while !third.is_finished() {
        desk.one.tells("notifications/cancelled", json!({"requestId": 3}));
        std::thread::sleep(Duration::from_millis(5));
    }
    desk.answers(Reply::Yes(String::new()));
    assert_eq!(text(&second.join().unwrap()), "clicked");
    assert_eq!(desk.echo.done(), ["clicked e2"]);
}

/// Whatever its feature calls it, and whatever is in the settings: only the
/// tools that the setting takes are offered more than one call.
#[test]
fn a_tool_that_the_setting_does_not_take_asks_every_time() {
    let act = |_: &crate::Call| {
        let act = Act { doing: "drop it".into(), what: "drop prod".into(), place: None };
        Ok(Plan::act(act, done))
    };
    let tool = Tool::destroys("echo_drop", "Drops it.", schema(&[], &[]), act);
    let folder = tempfile::tempdir().unwrap();
    let options = Options { folder: folder.path().to_owned(), version: "1".into() };
    let window = Arc::new(Window::default());
    lock(&window.always).push("echo_drop".into());
    let feature = Feature::new("Echo", || true, "").tool(tool);
    let bridge = Bridge::new(options, vec![feature], window).unwrap();
    let agent = Agent::new(&bridge, "one");
    for _ in 0..2 {
        let call = agent.calls(1, "echo_drop", json!({}));
        eventually("it asks", || !bridge.questions().is_empty());
        let asked = bridge.questions().remove(0);
        assert_eq!(asked.question.detail, "echo_drop: drop prod");
        assert!(asked.question.choices.is_empty());
        assert_eq!(bridge.answer(asked.id, &Reply::Choice(0)), Err(AnswerError::NoSuchChoice));
        bridge.answer(asked.id, &Reply::Yes(String::new())).unwrap();
        assert_eq!(text(&call.join().unwrap()), "done");
    }
}
