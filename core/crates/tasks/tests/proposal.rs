//! A task that an agent proposes: what it may say, its words made visible, a No that holds,
//! and an isolation that never begins weaker. The cases are the Swift app's.

use std::time::{Duration, Instant};

use overterm_activity::agent::Agent;
use overterm_tasks::proposal::{Holds, Left, Made, Proposal, Proposed, sent, shown, starting};
use serde_json::{Value, json};

fn parse(given: Value) -> Result<Proposal, String> {
    Proposal::parse(given.as_object().unwrap())
}

#[test]
fn only_its_four_arguments_are_taken() {
    let all =
        json!({"branch": "fix/login", "base": "feat/login", "agent": "codex", "task": "Fix it"});
    let whole = Proposal {
        branch: "fix/login".into(),
        base: Some("feat/login".into()),
        agent: Some(Agent::Codex),
        text: "Fix it".into(),
    };
    assert_eq!(parse(all), Ok(whole));
    for extra in [
        "permission_mode",
        "arguments",
        "setup",
        "copy",
        "isolation",
        "network",
        "repository",
        "pane",
        "tab",
        "layout",
        "context",
        "container",
        "agents",
        "preset",
        "ports",
    ] {
        let mut given = json!({"branch": "fix/login", "task": "Fix it"});
        // Also where it says nothing.
        given[extra] = Value::Null;
        let said = parse(given).unwrap_err();
        assert!(said.contains(&format!("“{extra}”")), "{said}");
    }
    let odd = parse(json!({"branch": "a", "task": "b", "x\u{202e}": 1})).unwrap_err();
    assert!(odd.contains("“x\\u{202E}”"), "{odd}");
}

#[test]
fn a_branch_and_a_base_are_refs_and_nothing_else() {
    let long = "a".repeat(201);
    for bad in [
        "",
        "-b",
        "a b",
        "a..b",
        "a~1",
        "a^",
        "@",
        "HEAD",
        "x.lock",
        "a/",
        "/a",
        "a//b",
        ".a",
        "a;rm",
        "a\nb",
        "a\u{202E}b",
        "$(id)",
        &long,
    ] {
        assert!(parse(json!({"branch": bad, "task": "t"})).is_err(), "{bad:?}");
    }
    assert!(parse(json!({"branch": 3, "task": "t"})).is_err());
    for bad in ["", "-x", "a..b", "HEAD", "HEAD~2", "@", "@~1", "FETCH_HEAD", "ORIG_HEAD^", "a b"] {
        assert!(parse(json!({"branch": "b", "base": bad, "task": "t"})).is_err(), "{bad:?}");
    }
    for good in ["main", "origin/main", "v1.2", "main~2", "0123abc"] {
        let found = parse(json!({"branch": "b", "base": good, "task": "t"})).unwrap();
        assert_eq!(found.base.as_deref(), Some(good));
    }
    let bare = parse(json!({"branch": "b", "base": null, "agent": null, "task": "t"})).unwrap();
    assert_eq!((bare.base, bare.agent), (None, None));
    for bad in [json!("bash"), json!(1)] {
        assert!(parse(json!({"branch": "b", "agent": bad, "task": "t"})).is_err());
    }
}

#[test]
fn the_text_has_a_length_that_is_read_whole() {
    let task = |text: &str| parse(json!({"branch": "b", "task": text}));
    assert!(parse(json!({"branch": "b"})).is_err());
    assert!(task(" \n\u{A0}\t ").unwrap_err().ends_with("is empty."));
    assert!(task(&"a".repeat(4_000)).is_ok());
    assert!(task(&"a".repeat(4_001)).is_err());
    // Marks piled on one letter.
    assert!(task(&format!("a{}", "\u{301}".repeat(4_000))).is_err());
    // Too long once every character shows.
    assert!(task(&"\u{200B}".repeat(1_000)).is_err());
}

#[test]
fn nothing_in_the_text_is_out_of_sight() {
    let run = |blank: &str| format!("ls{}rm", blank.repeat(300));
    for (given, seen) in [
        ("Fix it\n  - one\n  - two\r\n\r\nDone", "Fix it\n  - one\n  - two\n\nDone"),
        ("a\u{1B}[8mb", "a\\u{1B}[8mb"),
        ("a\u{202E}b\u{200B}c", "a\\u{202E}b\\u{200B}c"),
        (&run(" "), "ls ⟨300 spaces⟩ rm"),
        (&run("\u{A0}"), "ls ⟨300 spaces⟩ rm"),
        (&run("\u{2800}"), "ls ⟨300 spaces⟩ rm"),
        (&format!("a{}b", "\n".repeat(80)), "a\n⟨79 empty lines⟩\nb"),
        (&format!("a\n{}b", " ".repeat(200)), "a\n⟨200 spaces⟩ b"),
        ("\n\n\nfirst", "first"),
        // Of an emoji one of them makes the picture; more can carry a text of their own.
        ("ok ⚠\u{FE0F} go", "ok ⚠\u{FE0F} go"),
        ("a\u{FE0F}\u{FE0F}", "a\u{FE0F}\\u{FE0F}"),
        ("a\u{E0101}\u{3164}", "a\\u{E0101}\\u{3164}"),
    ] {
        assert_eq!(shown(given), seen, "{given:?}");
        // What was read is what is sent.
        assert_eq!(shown(seen), seen);
    }
    let once = shown("a\u{7}  b\n\n\n\n\nc\td");
    assert_eq!(shown(&once), once);
}

#[test]
fn a_credential_in_it_is_masked() {
    let secret = format!("ghp_{}", "a1B2".repeat(9));
    let said = shown(&format!("use {secret}\nthen https://me:hunter22@example.test/x"));
    assert!(!said.contains(&secret) && !said.contains("hunter22"), "{said}");
    assert_eq!(shown(&said), said);
}

#[test]
fn what_is_sent_says_first_whose_it_is() {
    assert_eq!(
        sent("Fix it\nthen test", "Claude Code"),
        "Proposed by Claude Code in another worktree and approved by the person:\n\nFix it\nthen test"
    );
}

fn proposed(is_isolated: bool, text: &str) -> Proposed {
    Proposed {
        branch: "fix/a".into(),
        base: "main".into(),
        agent: Agent::Claude,
        text: text.into(),
        by: "Claude Code".into(),
        tab: "api".into(),
        is_isolated,
    }
}

#[test]
fn a_task_never_begins_weaker_than_who_proposed_it() {
    assert_eq!(proposed(false, "").weaker_note(false), None);
    assert_eq!(proposed(true, "").weaker_note(true), None);
    assert!(proposed(true, "").weaker_note(false).is_some());

    let has_sandbox = |it| matches!(it, Agent::Claude | Agent::Codex);
    let start = |asked, preferred, is_isolated, missing: Option<Agent>| {
        let caller = (Agent::Claude, is_isolated);
        starting(asked, preferred, caller, has_sandbox, |it| Some(it) != missing).ok()
    };
    assert_eq!(start(Some(Agent::Pi), None, false, None), Some(Agent::Pi));
    assert_eq!(start(Some(Agent::Pi), None, true, None), None, "it has no sandbox");
    assert_eq!(start(None, Some(Agent::Codex), false, None), Some(Agent::Codex));
    assert_eq!(start(None, Some(Agent::Pi), true, None), Some(Agent::Claude));
    assert_eq!(start(None, None, false, None), Some(Agent::Claude), "a shell reads no text");
    assert_eq!(start(Some(Agent::Codex), None, false, Some(Agent::Codex)), None);
}

#[test]
fn create_waits_for_an_untouched_text_to_be_read() {
    let asked = proposed(false, "long");
    assert!(asked.holds_create("long", true, false));
    assert!(!asked.holds_create("long", true, true));
    assert!(!asked.holds_create("long, edited", true, false));
    assert!(!asked.holds_create("long", false, false), "a shell is sent nothing");
}

#[test]
fn the_caller_hears_what_changed_by_name_alone() {
    let asked = proposed(false, "Fix it");
    let left = Left { branch: "fix/b", base: "main", agent: None, text: "My own private words" };
    let changed = asked.changes(&left);
    assert_eq!(changed, ["the branch", "the agent", "the task's text"]);
    let tasks = vec![("fix/b".to_owned(), "/r/proj-wt-fix-b".into())];
    let said = Made { tasks, changed, has_agent: false }.told();
    assert_eq!(
        said,
        "Started: the person created the task — branch fix/b in /r/proj-wt-fix-b, with a shell and no agent. They changed the branch, the agent, and the task's text first. It is theirs from here: you can't read it, type into it or stop it, and you won't hear when it ends."
    );
    let same = Left { branch: "fix/a", agent: Some(Agent::Claude), text: "Fix it\n", ..left };
    assert!(asked.changes(&same).is_empty());
}

#[test]
fn a_no_holds() {
    let mut holds = Holds::default();
    let start = Instant::now();
    let at = |seconds: u64| start + Duration::from_secs(seconds);
    let may = |holds: &Holds<u32>, agent, branch, text, seconds| {
        holds.refusal("p", &agent, (branch, text), at(seconds)).is_none()
    };
    assert!(may(&holds, 1, "a", "one", 0));
    assert!(!holds.declined("p", 1, ("a", "one"), at(0)));
    assert!(!may(&holds, 1, "b", "two", 59), "any for a minute");
    assert!(may(&holds, 1, "b", "two", 61));
    assert!(!may(&holds, 1, "a", "else", 5_000), "the same branch, for good");
    assert!(!may(&holds, 1, "c", "  ONE ", 5_000), "the same words");
    assert!(holds.refusal("q", &1, ("a", "one"), at(0)).is_none(), "another pane's own");
    assert!(may(&holds, 2, "a", "one", 100), "another agent in the pane");
    assert!(!may(&holds, 2, "b", "two", 30), "but not its way past the minute");

    assert!(!holds.declined("p", 1, ("b", "two"), at(100)));
    assert!(holds.declined("p", 1, ("c", "three"), at(200)));
    assert!(holds.is_held("p") && !holds.is_held("q"));
    assert!(!may(&holds, 1, "d", "four", 90_000) && !may(&holds, 2, "d", "four", 90_000));
    holds.allow_again("p");
    assert!(may(&holds, 1, "d", "four", 201));
    assert!(!may(&holds, 1, "c", "x", 201), "what was declined stays so");

    // Three far apart hold nothing.
    let mut slow = Holds::default();
    for it in 0..5 {
        let one = format!("{it}");
        assert!(!slow.declined("p", 1, (&one, &one), at(it * 400)));
    }
    slow.forget("p");
    assert!(may(&slow, 1, "0", "0", 1_600));
}
