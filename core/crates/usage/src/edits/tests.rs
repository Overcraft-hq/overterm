use std::fs::OpenOptions;
use std::io::Write;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::reasons::differing;

static NEVER: AtomicBool = AtomicBool::new(false);
const SESSION: &str = "0199a1b2-0000-7000-8000-00000000000";
/// When the made-up logs begin.
const BEGIN: i64 = 1_798_000_000;

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(BEGIN + second).unwrap()
}

/// What `log` has made of these lines: `file: why`, and how it is known.
fn said(mut log: Log, lines: &[Value]) -> Vec<String> {
    lines.iter().for_each(|line| log.take(line.to_string().as_bytes()));
    let words = |made: &Made| {
        let why = made.reason.as_ref().map_or_else(
            || log.title().map_or_else(|| "?".to_owned(), |title| format!("({title})")),
            |reason| match reason.source {
                Source::Said => reason.text.clone(),
                Source::Asked => format!("> {}", reason.text),
                Source::Title => unreachable!("a title is given to it later"),
            },
        );
        format!("{}: {why}", made.file)
    };
    log.made().iter().map(words).collect()
}

/// Lines as Claude Code 2.1 writes them: one part of a message on each.
mod by_claude {
    use super::*;

    pub fn line(second: i64, kind: &str, content: Value) -> Value {
        json!({"parentUuid": "p", "isSidechain": false, "type": kind, "cwd": "/src/shop",
            "userType": "external", "timestamp": at(second).to_string(),
            "message": {"role": kind, "model": "claude-opus-5-6", "content": content}})
    }

    pub fn asked(second: i64, text: &str) -> Value {
        line(second, "user", json!(text))
    }

    pub fn said(second: i64, text: &str) -> Value {
        line(second, "assistant", json!([{"type": "text", "text": text}]))
    }

    pub fn thought(second: i64, text: &str) -> Value {
        line(second, "assistant", json!([{"type": "thinking", "thinking": text}]))
    }

    pub fn calls(second: i64, id: &str, tool: &str, input: Value) -> Value {
        let call = json!({"type": "tool_use", "id": id, "name": tool, "input": input});
        line(second, "assistant", json!([call]))
    }

    pub fn edit(second: i64, id: &str, file: &str) -> Value {
        let input = json!({"file_path": file, "old_string": "\"text\"", "new_string": "b"});
        calls(second, id, "Edit", input)
    }

    /// As an agent's log has it that another one started.
    pub fn done(second: i64, id: &str) -> Value {
        let text = "The file has been updated successfully.";
        line(second, "user", json!([{"type": "tool_result", "tool_use_id": id, "content": text}]))
    }

    pub fn changed(second: i64, id: &str, hunks: &[[u32; 4]]) -> Value {
        let hunk = |[old, lines, new, now]: &[u32; 4]| {
            json!({"oldStart": old, "oldLines": lines, "newStart": new, "newLines": now,
                "lines": ["-a", "+b"]})
        };
        let patch: Vec<Value> = hunks.iter().map(hunk).collect();
        let result = json!({"filePath": "/x", "originalFile": "a\n", "structuredPatch": patch});
        with(done(second, id), "toolUseResult", result)
    }

    pub fn with(mut line: Value, name: &str, value: Value) -> Value {
        line[name] = value;
        line
    }

    /// Three lines: said, called and done.
    pub fn made(second: i64, id: &str, file: &str, why: &str) -> [Value; 3] {
        [said(second, why), edit(second, id, file), changed(second, id, &[[1, 1, 1, 2]])]
    }
}

/// Lines as Codex writes them.
mod by_codex {
    use super::*;

    pub fn line(second: i64, kind: &str, payload: Value) -> Value {
        json!({"timestamp": at(second).to_string(), "type": kind, "payload": payload})
    }

    pub fn meta(session: &str, folder: &str) -> Value {
        line(0, "session_meta", json!({"id": session, "cwd": folder}))
    }

    pub fn event(second: i64, kind: &str, message: &str) -> Value {
        line(second, "event_msg", json!({"type": kind, "message": message}))
    }

    pub fn message(second: i64, role: &str, text: &str) -> Value {
        let content = json!([{"type": "input_text", "text": text}]);
        line(second, "response_item", json!({"type": "message", "role": role, "content": content}))
    }

    pub fn patch(second: i64, id: &str, files: &[&str]) -> Value {
        let files: String = files.iter().map(|file| format!("*** {file}\n@@\n-a\n+b\n")).collect();
        let patch = format!("*** Begin Patch\n{files}*** End Patch\n");
        line(
            second,
            "response_item",
            json!({"type": "custom_tool_call", "call_id": id, "name": "apply_patch",
                "input": patch}),
        )
    }

    pub fn answers(second: i64, id: &str, output: &str) -> Value {
        let payload = json!({"type": "custom_tool_call_output", "call_id": id, "output": output});
        line(second, "response_item", payload)
    }

    pub fn done(second: i64, id: &str) -> Value {
        answers(second, id, "Exit code: 0\nSuccess. Updated the following files:\nM a\n")
    }
}

fn claude(lines: &[Value]) -> Vec<String> {
    said(Log::Claude(claude::Log::default()), lines)
}

fn codex(lines: &[Value]) -> Vec<String> {
    said(Log::Codex(codex::Log::new("/src/shop")), lines)
}

#[test]
fn why_claude_code_changed_a_file_is_what_it_said_last() {
    use by_claude::*;
    let lines = [
        asked(0, "the parser loses a line"),
        said(1, "I look at the parser."),
        calls(2, "1", "Bash", json!({"command": "make test"})),
        done(3, "1"),
        said(4, "The loop stops one line early."),
        thought(5, "is it the bound?"),
        edit(6, "2", "/src/shop/parser.rs"),
        changed(7, "2", &[[3, 1, 3, 1], [40, 2, 40, 3]]),
        edit(8, "3", "/src/shop/tests.rs"),
        // Another one's answer comes before its own.
        calls(8, "4", "Bash", json!({"command": "make"})),
        done(9, "4"),
        done(9, "3"),
        asked(10, "and the docs"),
        thought(11, "the docs"),
        calls(12, "5", "NotebookEdit", json!({"notebook_path": "/src/shop/a.ipynb"})),
        done(13, "5"),
    ];
    let expected = [
        "/src/shop/parser.rs: The loop stops one line early.",
        "/src/shop/tests.rs: The loop stops one line early.",
        "/src/shop/a.ipynb: > and the docs",
    ];
    assert_eq!(claude(&lines), expected);

    let mut log = claude::Log::default();
    lines.iter().for_each(|line| log.take(line.to_string().as_bytes()));
    let hunk = |old_start, old_lines, new_start, new_lines| Hunk {
        old_start,
        old_lines,
        new_start,
        new_lines,
    };
    assert_eq!(log.made[0].hunks, [hunk(3, 1, 3, 1), hunk(40, 2, 40, 3)]);
    assert_eq!(log.made[0].at, Some(at(7)), "when the file changed");
    assert_eq!((&log.made[1].hunks[..], log.made[1].is_new), (&[][..], false));
}

#[test]
fn older_versions_write_a_message_on_one_line() {
    use by_claude::*;
    let call = json!({"type": "tool_use", "id": "1", "name": "Write",
        "input": {"file_path": "/src/shop/CHANGES", "content": "# Changes"}});
    let parts = json!([{"type": "text", "text": "Easier to follow."},
        {"type": "thinking", "thinking": "hm"}, call]);
    let result = json!({"type": "create", "filePath": "/src/shop/CHANGES", "structuredPatch": []});
    let lines = [line(1, "assistant", parts), with(done(2, "1"), "toolUseResult", result)];
    assert_eq!(claude(&lines), ["/src/shop/CHANGES: Easier to follow."]);
    let mut log = claude::Log::default();
    lines.iter().for_each(|line| log.take(line.to_string().as_bytes()));
    assert!(log.made[0].is_new);
}

#[test]
fn an_edit_that_failed_changed_nothing() {
    use by_claude::*;
    let failed = |id: &str, content: Value| {
        let part = json!({"type": "tool_result", "tool_use_id": id});
        line(3, "user", json!([with(part, "content", content)]))
    };
    let mut refused = failed("2", json!("no"));
    refused["message"]["content"][0]["is_error"] = json!(true);
    let lines = [
        said(1, "I replace the call."),
        edit(2, "1", "/src/shop/a.rs"),
        failed("1", json!("<tool_use_error>String to replace not found</tool_use_error>")),
        edit(2, "2", "/src/shop/a.rs"),
        refused,
        edit(2, "3", "/src/shop/a.rs"),
        with(failed("3", json!("no")), "toolUseResult", json!("Error: not found")),
        said(4, "It was spelled in another way."),
        edit(5, "4", "/src/shop/a.rs"),
        with(done(6, "4"), "toolUseResult", json!([{"type": "text", "text": "x"}])),
        // Nobody answered yet.
        edit(7, "5", "/src/shop/b.rs"),
    ];
    assert_eq!(claude(&lines), ["/src/shop/a.rs: It was spelled in another way."]);
}

#[test]
fn what_begins_something_else_and_what_doesnt() {
    use by_claude::*;
    let why = |line: Value| {
        let lines = [
            json!({"type": "ai-title", "aiTitle": "Fix the login"}),
            asked(0, "first"),
            said(1, "Before."),
            line,
            edit(3, "1", "/a"),
            changed(4, "1", &[]),
        ];
        claude(&lines).concat()
    };
    let origin = |text: &str, kind: &str| {
        with(with(asked(2, text), "origin", json!({"kind": kind})), "isMeta", json!(true))
    };
    let command = "<command-name>/release</command-name>\n<command-args>2.1</command-args>";
    let picture = json!([{"type": "image", "source": {"type": "base64", "data": "AAAA"}},
        {"type": "text", "text": "like this"}]);
    for (line, expected) in [
        (asked(2, "second"), "/a: > second"),
        (line(2, "user", picture), "/a: > like this"),
        (origin("now the tests", "coordinator"), "/a: > now the tests"),
        (origin("the build is over", "task-notification"), "/a: (Fix the login)"),
        (asked(2, "<task-notification>done</task-notification>"), "/a: (Fix the login)"),
        (asked(2, command), "/a: (Fix the login)"),
        (
            json!({"type": "attachment", "attachment": {"type": "queued_command",
                "commandMode": "prompt", "prompt": "and the README"}}),
            "/a: > and the README",
        ),
        (with(asked(2, "a skill's text"), "isMeta", json!(true)), "/a: Before."),
        (with(asked(2, "what came before"), "isCompactSummary", json!(true)), "/a: Before."),
        (asked(2, "<system-reminder>be brief</system-reminder>"), "/a: Before."),
        (asked(2, "[Request interrupted by user]"), "/a: Before."),
        (asked(2, "<local-command-stdout>Set the model</local-command-stdout>"), "/a: Before."),
        (said(2, " \n"), "/a: Before."),
        (with(said(2, "API Error: overloaded"), "isApiErrorMessage", json!(true)), "/a: Before."),
        // Another agent's words, on a line in between.
        (with(said(2, "Mine."), "isSidechain", json!(true)), "/a: Before."),
        (json!({"type": "assistant", "message": "text"}), "/a: Before."),
    ] {
        assert_eq!(why(line.clone()), expected, "{line}");
    }
}

#[test]
fn a_title_is_the_persons_first() {
    use by_claude::*;
    let title = |kind: &str, name: &str, text: &str| json!({"type": kind, name: text});
    let command = asked(0, "<command-name>/release</command-name>");
    let made = [command, edit(1, "1", "/a"), changed(2, "1", &[])];
    let with = |titles: &[Value]| claude(&[&made[..], titles].concat()).concat();
    assert_eq!(with(&[]), "/a: ?");
    let summary = title("summary", "summary", "Work");
    let own = title("ai-title", "aiTitle", "Ship it");
    let persons = title("custom-title", "customTitle", "Release 2.0");
    assert_eq!(with(std::slice::from_ref(&summary)), "/a: (Work)");
    assert_eq!(with(&[own.clone(), summary]), "/a: (Ship it)");
    assert_eq!(
        with(&[persons, own, title("custom-title", "customTitle", "")]),
        "/a: (Release 2.0)"
    );
}

#[test]
fn why_codex_changed_a_file() {
    use by_codex::*;
    let lines = [
        meta("s", "/src/shop"),
        message(1, "user", "<environment_context>…</environment_context>"),
        // It stands there twice.
        message(1, "user", "make b count"),
        event(1, "user_message", "make b count"),
        patch(2, "1", &["Update File: b.txt", "Add File: new.txt", "Delete File: old.txt"]),
        done(3, "1"),
        // It tells the model of a skill: nobody asked for that.
        message(3, "user", "<skill>\nhow to write tests\n</skill>"),
        event(4, "agent_message", "It needs a second line."),
        patch(5, "2", &["Update File: src/a.txt\n*** Move to: src/c.txt"]),
        done(6, "2"),
        patch(7, "3", &["Update File: b.txt"]),
        answers(8, "3", "apply_patch verification failed: Failed to find expected lines"),
        line(9, "turn_context", json!({"cwd": "/src/shop/core"})),
        patch(10, "4", &["Update File: ../b.txt"]),
        done(11, "4"),
        event(12, "user_message", "thanks"),
        patch(13, "5", &["Update File: b.txt"]),
    ];
    let expected = [
        "/src/shop/b.txt: > make b count",
        "/src/shop/new.txt: > make b count",
        "/src/shop/old.txt: > make b count",
        "/src/shop/src/a.txt: It needs a second line.",
        "/src/shop/src/c.txt: It needs a second line.",
        "/src/shop/b.txt: It needs a second line.",
    ];
    assert_eq!(codex(&lines), expected);
}

#[test]
fn codex_says_where_when_it_keeps_what_it_did() {
    use by_codex::*;
    let end = |id: &str, is_done: bool| {
        line(
            4,
            "event_msg",
            json!({"type": "patch_apply_end", "call_id": id, "success": is_done,
                "changes": {"/src/shop/a.txt": {"type": "update",
                    "unified_diff": "@@ -3,2 +3,3 @@\n-x\n+y\n+z\n"}}}),
        )
    };
    let mut log = codex::Log::new("/src/shop");
    let lines = [
        message(1, "user", "go"),
        patch(2, "1", &["Update File: a.txt"]),
        end("1", true),
        done(5, "1"),
        patch(6, "2", &["Update File: a.txt"]),
        end("2", false),
    ];
    lines.iter().for_each(|line| log.take(line.to_string().as_bytes()));
    assert_eq!(log.made.len(), 1);
    let hunk = Hunk { old_start: 3, old_lines: 2, new_start: 3, new_lines: 3 };
    assert_eq!(log.made[0].hunks, [hunk]);
    assert_eq!(log.made[0].reason.as_ref().unwrap().text, "go", "the oldest say it only there");
}

/// A home of made-up logs, and a checkout beside it.
struct Home {
    folder: TempDir,
    checkout: String,
}

impl Home {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let checkout = folder.path().canonicalize().unwrap().join("shop");
        fs::create_dir(&checkout).unwrap();
        Self { folder, checkout: as_agents_write(&checkout) }
    }

    /// Writes on in a log, in that second.
    fn write(&self, second: u64, path: &str, lines: &[Value]) -> PathBuf {
        let path = self.folder.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = OpenOptions::new().create(true).append(true).open(&path).unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
        let at = Duration::from_secs(BEGIN as u64 + second);
        file.set_modified(SystemTime::UNIX_EPOCH + at).unwrap();
        path
    }

    /// In the log of Claude Code's session `id` that was started in `folder`.
    fn claude(&self, second: u64, id: usize, folder: &str, lines: &[Value]) -> PathBuf {
        let lines: Vec<Value> =
            lines.iter().map(|line| by_claude::with(line.clone(), "cwd", json!(folder))).collect();
        self.write(second, &format!("{}.jsonl", session_in(folder, id)), &lines)
    }

    fn edits(&self) -> Edits {
        Edits::new(Places::find(self.folder.path(), |_| None))
    }

    /// What was made in the checkout since `second`, `file: why` for each reason.
    fn made(&self, edits: &mut Edits, worktrees: &[&str], second: i64) -> Vec<String> {
        let worktrees: Vec<String> = worktrees.iter().map(|&it| it.to_owned()).collect();
        let checkout = Checkout { folder: &self.checkout, worktrees: &worktrees };
        let found = edits.made(checkout, at(second), &NEVER);
        assert!(!found.is_cancelled);
        let mut files: Vec<_> = found.files.into_iter().collect();
        files.sort_by(|(one, _), (other, _)| one.cmp(other));
        let words = |(file, edits): &(String, Vec<Edit>)| {
            let reasons = differing(edits, 9);
            reasons.iter().map(|edit| format!("{file}: {}", edit.reason.text)).collect::<Vec<_>>()
        };
        files.iter().flat_map(words).collect()
    }
}

/// Windows' own name of a folder has more before it than an agent writes down.
fn as_agents_write(folder: &Path) -> String {
    folder.to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
}

fn session_in(folder: &str, id: usize) -> String {
    let project: String =
        folder.chars().map(|it| if it.is_ascii_alphanumeric() { it } else { '-' }).collect();
    format!(".claude/projects/{project}/{SESSION}{id}")
}

#[test]
fn a_checkouts_files_and_the_newest_first() {
    let home = Home::new();
    let file = |name: &str| format!("{}/{name}", home.checkout);
    let one = [
        by_claude::made(10, "1", &file("src/main.rs"), "First."),
        by_claude::made(20, "2", &file("src/main.rs"), "Then."),
        by_claude::made(21, "3", &file("src/main.rs"), "Then."),
        by_claude::made(22, "4", "/elsewhere/main.rs", "Not here."),
        by_claude::made(23, "5", &format!("{}s/main.rs", home.checkout), "Beside it."),
    ];
    home.claude(30, 1, &home.checkout, &one.concat());
    // Below it, by the other agent.
    let below = file("src");
    let id = format!("{SESSION}7");
    let two = [
        by_codex::meta(&id, &below),
        by_codex::event(14, "user_message", "make it green"),
        by_codex::patch(15, "1", &["Update File: main.rs"]),
        by_codex::done(16, "1"),
    ];
    let rollout = format!(".codex/sessions/2026/12/27/rollout-2026-12-27T10-00-00-{id}.jsonl");
    home.write(31, &rollout, &two);
    let made = home.made(&mut home.edits(), &[], 0);
    assert_eq!(made, ["src/main.rs: Then.", "src/main.rs: make it green", "src/main.rs: First."]);

    let checkout = Checkout { folder: &home.checkout, worktrees: &[] };
    let found = home.edits().made(checkout, at(0), &NEVER);
    let edits = &found.files["src/main.rs"];
    let seconds: Vec<_> = edits.iter().map(|edit| edit.at.unwrap().as_second() - BEGIN).collect();
    assert_eq!(seconds, [21, 20, 16, 10], "every one of them, for what changed where");
    assert_eq!((edits[2].agent, &edits[2].session), (Agent::Codex, &id));

    // What was there before the branch isn't of it.
    assert_eq!(
        home.made(&mut home.edits(), &[], 15),
        ["src/main.rs: Then.", "src/main.rs: make it green"]
    );
    assert!(home.made(&mut home.edits(), &[], 40_000).is_empty());
}

#[test]
fn what_an_agent_did_that_the_session_started_is_the_sessions() {
    let home = Home::new();
    let file = format!("{}/a.rs", home.checkout);
    let title = json!({"type": "ai-title", "aiTitle": "Fix the login"});
    home.claude(1, 1, &home.checkout, &[by_claude::asked(1, "go"), title]);
    let own = |second: i64, id: &str| {
        let line = by_claude::edit(second, id, &file);
        by_claude::with(by_claude::with(line, "isSidechain", json!(true)), "agentId", json!("a1"))
    };
    let agent = format!("{}/subagents/agent-a1.jsonl", session_in(&home.checkout, 1));
    home.write(2, &agent, &[own(2, "1"), by_claude::done(3, "1")]);
    let checkout = Checkout { folder: &home.checkout, worktrees: &[] };
    let found = home.edits().made(checkout, at(0), &NEVER);
    let [edit] = &found.files["a.rs"][..] else { panic!("one: {:?}", found.files) };
    assert_eq!(edit.reason.text, "Fix the login");
    assert_eq!(edit.reason.source, Source::Title);
    assert_eq!(edit.session, format!("{SESSION}1"));
}

#[test]
fn an_agent_in_another_worktree_isnt_this_ones_but_for_the_main_one() {
    let home = Home::new();
    let main = as_agents_write(&home.folder.path().canonicalize().unwrap().join("main"));
    let main = main.as_str();
    let inside = format!("{}/.worktrees/next", home.checkout);
    let file = |name: &str| format!("{}/{name}", home.checkout);
    let made = |name: &str| by_claude::made(5, "1", &file(name), "So.");
    home.claude(10, 1, main, &made("from-main"));
    home.claude(10, 2, &format!("{main}/below"), &made("from-below-main"));
    home.claude(10, 3, &inside, &made("from-inside"));
    home.claude(10, 4, &home.checkout, &made("own"));
    let worktrees = [main, &home.checkout, &inside];
    assert_eq!(home.made(&mut home.edits(), &worktrees, 0), ["from-main: So.", "own: So."]);
    // Nobody said that there is a worktree in it.
    assert_eq!(home.made(&mut home.edits(), &[], 0), ["from-inside: So.", "own: So."]);
}

#[test]
fn only_what_is_new_is_read_again() {
    let home = Home::new();
    let file = format!("{}/a.rs", home.checkout);
    let [said, called, done] = by_claude::made(1, "1", &file, "First.");
    let log = home.claude(1, 1, &home.checkout, &[said, called]);
    let mut edits = home.edits();
    assert!(home.made(&mut edits, &[], 0).is_empty());
    let first = edits.bytes();
    assert_eq!(first, fs::metadata(&log).unwrap().len());
    // Nobody wrote to it.
    home.made(&mut edits, &[], 0);
    assert_eq!(edits.bytes(), first);
    // The answer to what was called before.
    home.claude(2, 1, &home.checkout, &[done]);
    assert_eq!(home.made(&mut edits, &[], 0), ["a.rs: First."]);
    assert_eq!(edits.bytes(), fs::metadata(&log).unwrap().len());

    // Another file is in its place, longer than it was.
    fs::remove_file(&log).unwrap();
    let mut lines = vec![by_claude::asked(1, &"x".repeat(5000))];
    lines.extend(by_claude::made(3, "1", &file, "Another."));
    home.claude(3, 1, &home.checkout, &lines);
    assert_eq!(home.made(&mut edits, &[], 0), ["a.rs: Another."]);

    fs::remove_file(&log).unwrap();
    assert!(home.made(&mut edits, &[], 0).is_empty());
}

#[test]
fn told_to_stop_it_goes_on_the_next_time() {
    let home = Home::new();
    let file = format!("{}/a.rs", home.checkout);
    home.claude(1, 1, &home.checkout, &by_claude::made(1, "1", &file, "First."));
    let mut edits = home.edits();
    let checkout = Checkout { folder: &home.checkout, worktrees: &[] };
    let found = edits.made(checkout, at(0), &AtomicBool::new(true));
    assert_eq!(found, Found { files: HashMap::new(), is_cancelled: true });
    assert_eq!(home.made(&mut edits, &[], 0), ["a.rs: First."]);
}

#[test]
fn a_reason_has_no_secret_in_it_and_isnt_endless() {
    use by_claude::*;
    let mut log = claude::Log::default();
    let text = format!("the key is\nAPI_KEY=hunter2hunter2\n{}", "ş".repeat(3000));
    for line in [asked(0, &text), edit(1, "1", "/a"), changed(2, "1", &[])] {
        log.take(line.to_string().as_bytes());
    }
    let reason = &log.made[0].reason.as_ref().unwrap().text;
    assert!(reason.starts_with("the key is\n") && !reason.contains("hunter2"), "{reason}");
    assert_eq!(reason.chars().count(), REASON);
}

#[cfg(unix)]
#[test]
fn a_file_is_named_as_git_names_it_whatever_links_lead_there() {
    let home = Home::new();
    let link = home.folder.path().join("link");
    std::os::unix::fs::symlink(&home.checkout, &link).unwrap();
    let link = link.to_str().unwrap();
    fs::create_dir(format!("{}/src", home.checkout)).unwrap();
    std::os::unix::fs::symlink("src", format!("{}/other", home.checkout)).unwrap();
    std::os::unix::fs::symlink("main.rs", format!("{}/src/link.rs", home.checkout)).unwrap();
    let made = |id: &str, file: String| by_claude::made(1, id, &file, "So.");
    let lines = [
        made("1", format!("{link}/src/main.rs")),
        made("2", format!("{}/other/lib.rs", home.checkout)),
        // Git has the link, not what it leads to.
        made("3", format!("{link}/src/link.rs")),
        // Its folder is gone as well.
        made("4", format!("{link}/gone/below/a.rs")),
    ];
    home.claude(1, 1, &home.checkout, &lines.concat());
    let expected =
        ["gone/below/a.rs: So.", "src/lib.rs: So.", "src/link.rs: So.", "src/main.rs: So."];
    assert_eq!(home.made(&mut home.edits(), &[], 0), expected);
    // The person has it open by the link.
    let checkout = Checkout { folder: link, worktrees: &[] };
    assert_eq!(home.edits().made(checkout, at(0), &NEVER).files.len(), 4);
}
