use std::fs::{self, OpenOptions};
use std::io::Write;

use proptest::prelude::*;
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::codex::Codex;

static NEVER: AtomicBool = AtomicBool::new(false);

/// One log, written to as an agent would.
struct Written {
    folder: TempDir,
    agent: Agent,
    sessions: Sessions,
}

impl Written {
    fn new(agent: Agent, lines: &[Value]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut it = Self { folder, agent, sessions: Sessions::default() };
        it.add(lines);
        it
    }

    fn log(&self) -> PathBuf {
        self.folder.path().join("log.jsonl")
    }

    fn add(&mut self, lines: &[Value]) {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        self.write(text.as_bytes());
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut file = OpenOptions::new().create(true).append(true).open(self.log()).unwrap();
        file.write_all(bytes).unwrap();
    }

    fn doing(&mut self) -> Doing {
        self.sessions.doing(self.agent, &self.log(), &NEVER).unwrap()
    }
}

/// What is said of `lines`, which is the same however many of them were there
/// the first time.
fn doing(agent: Agent, lines: &[Value]) -> Doing {
    let whole = Doing { updated: None, ..Written::new(agent, lines).doing() };
    for first in 0..lines.len() {
        let mut written = Written::new(agent, &lines[..first]);
        written.doing();
        for line in &lines[first..] {
            written.add(std::slice::from_ref(line));
            written.doing();
        }
        let grown = Doing { updated: None, ..written.doing() };
        assert_eq!(grown, whole, "read again after each line from {first} on");
    }
    whole
}

fn claude(lines: &[Value]) -> Doing {
    doing(Agent::Claude, lines)
}

fn codex(lines: &[Value]) -> Doing {
    doing(Agent::Codex, lines)
}

fn text(text: &str) -> Option<String> {
    Some(text.to_owned())
}

fn tool_of(doing: &Doing) -> Option<(&str, bool)> {
    doing.tool.as_ref().map(|tool| (tool.words.as_str(), tool.is_running))
}

// Claude Code's lines, as its transcripts have them.

fn with(mut line: Value, more: Value) -> Value {
    line.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    line
}

fn typed(content: impl Into<Value>) -> Value {
    let message = json!({"role": "user", "content": content.into()});
    json!({"parentUuid": null, "isSidechain": false, "type": "user", "message": message,
        "cwd": "/src/shop", "gitBranch": "fix-login"})
}

fn answer(part: Value) -> Value {
    let usage = json!({"input_tokens": 3, "cache_read_input_tokens": 40_000,
        "cache_creation_input_tokens": 2_000, "output_tokens": 900});
    let message = json!({"model": "claude-opus-5-6", "content": [part], "usage": usage});
    json!({"parentUuid": "a", "isSidechain": false, "type": "assistant", "message": message,
        "cwd": "/src/shop", "gitBranch": "fix-login"})
}

fn words(text: &str) -> Value {
    answer(json!({"type": "text", "text": text}))
}

fn call(id: &str, name: &str, input: Value) -> Value {
    answer(json!({"type": "tool_use", "id": id, "name": name, "input": input}))
}

fn result(id: &str) -> Value {
    typed(json!([{"type": "tool_result", "tool_use_id": id, "content": "ok"}]))
}

#[test]
fn what_claude_is_doing() {
    let title = json!({"type": "ai-title", "aiTitle": "Fix the flaky login", "sessionId": "s"});
    let input = json!({"command": "make test\nmake lint", "description": "Run the tests"});
    let lines = [title, typed("make the login test pass"), words("I found the race.")];
    let running = [&lines[..], &[call("1", "Bash", input)]].concat();
    let doing = claude(&running);
    assert_eq!(doing.title, text("Fix the flaky login"));
    assert_eq!(doing.request, text("make the login test pass"));
    assert_eq!(doing.reply, text("I found the race."));
    assert_eq!(tool_of(&doing), Some(("Bash: make test", true)));
    assert_eq!(doing.branch, text("fix-login"));
    assert_eq!(doing.folder, text("/src/shop"));
    // What the model answered isn't what it was sent.
    assert_eq!(doing.context, Some(Context { tokens: 42_003, window: None }));

    let thinking = claude(&[&running[..], &[result("1")]].concat());
    assert_eq!(tool_of(&thinking), Some(("Bash: make test", false)));
    assert_eq!(thinking.request, doing.request, "a tool's answer isn't a request");
    let said = claude(&[&running[..], &[result("1"), words("They pass.")]].concat());
    assert_eq!((said.reply, said.tool), (text("They pass."), None));
}

#[test]
fn a_tool_is_said_by_what_it_was_given() {
    for (name, input, words) in [
        ("Read", json!({"file_path": "/src/shop/a.rs", "limit": 5}), "Read: /src/shop/a.rs"),
        ("Grep", json!({"pattern": "fn main", "path": "src"}), "Grep: fn main"),
        ("Task", json!({"description": "Look around", "prompt": "…"}), "Task: Look around"),
        ("Skill", json!({"skill": "release"}), "Skill: release"),
        ("TodoWrite", json!({"todos": []}), "TodoWrite"),
        ("Bash", json!({"command": "\n  ls -la  \n"}), "Bash: ls -la"),
        ("Bash", json!({"command": 5}), "Bash"),
        ("Bash", json!(null), "Bash"),
    ] {
        assert_eq!(tool_of(&claude(&[call("1", name, input)])), Some((words, true)));
    }
}

#[test]
fn of_several_tools_the_one_that_still_runs_is_said() {
    let bash = |id: &str, command: &str| call(id, "Bash", json!({"command": command}));
    let lines = [typed("go"), bash("1", "one"), bash("2", "two"), bash("3", "three")];
    assert_eq!(tool_of(&claude(&lines)), Some(("Bash: three", true)));
    let lines = [&lines[..], &[result("3"), result("2")]].concat();
    assert_eq!(tool_of(&claude(&lines)), Some(("Bash: one", true)));
    let lines = [&lines[..], &[result("1")]].concat();
    assert_eq!(tool_of(&claude(&lines)), Some(("Bash: three", false)));
}

#[test]
fn what_nobody_typed_is_no_request() {
    let meta = json!({"isMeta": true});
    let notes = [
        with(typed("Base directory for this skill: /x"), meta.clone()),
        typed("<system-reminder>be brief</system-reminder>"),
        typed("<bash-input>ls</bash-input>"),
        typed("Caveat: these were made by the person"),
        typed("  "),
        typed(json!([{"type": "image", "source": {"type": "base64", "data": "aaaa"}}])),
        with(typed("This session is being continued"), json!({"isCompactSummary": true})),
        with(typed("And before that"), json!({"isVisibleInTranscriptOnly": true})),
        with(typed("Look for the race"), json!({"isSidechain": true})),
        with(words("There is one in login.rs"), json!({"isSidechain": true})),
        json!({"type": "progress", "data": {"type": "text"}}),
        json!({"type": "summary", "summary": "Older", "leafUuid": "x"}),
        json!([1, 2]),
        json!({"type": 5, "message": null}),
    ];
    let lines = [&[typed("ship it"), call("1", "Bash", json!({"command": "make"}))], &notes[..]];
    let doing = claude(&lines.concat());
    assert_eq!(doing.request, text("ship it"));
    assert_eq!(tool_of(&doing), Some(("Bash: make", true)));
    assert_eq!(doing.reply, None);
}

#[test]
fn what_was_asked_in_another_way_is_a_request() {
    let asked = |lines: &[Value]| {
        claude(&[&[typed("ship it"), call("1", "Bash", json!({}))], lines].concat())
    };
    let picture = json!([{"type": "image", "source": {}}, {"type": "text", "text": "why red?"}]);
    let command = |name: &str, given: &str| {
        typed(format!(
            "<command-message>{name} is running…</command-message>\n\
             <command-name>/{name}</command-name>\n<command-args>{given}</command-args>"
        ))
    };
    let queued = |prompt: Value, mode: &str| {
        let attachment = json!({"type": "queued_command", "prompt": prompt, "commandMode": mode});
        json!({"type": "attachment", "attachment": attachment})
    };
    let of_an_agent = json!({"isMeta": true, "origin": {"kind": "coordinator"}});
    for (lines, request) in [
        (vec![typed(picture.clone())], "why red?"),
        (vec![command("release", "2.1")], "/release 2.1"),
        (vec![command("release", "")], "/release"),
        (vec![queued(json!("the docs too"), "prompt")], "the docs too"),
        (vec![queued(picture, "prompt")], "why red?"),
        (vec![with(typed("now the tests"), of_an_agent)], "now the tests"),
    ] {
        let doing = asked(&lines);
        assert_eq!(doing.request, text(request));
        assert_eq!(doing.tool, None, "{request}: what it did before is over");
    }
    // A command that Claude Code answers itself asks the agent for nothing.
    let own = typed("<local-command-stdout>Set the model</local-command-stdout>");
    let doing = asked(&[command("model", "opus"), own]);
    assert_eq!(doing.request, text("ship it"));
    assert_eq!(tool_of(&doing), Some(("Bash", true)));
    // A notice that a tool in the background is done.
    let notice = queued(json!("<task-notification>done</task-notification>"), "task-notification");
    assert_eq!(asked(&[notice]).request, text("ship it"));
    // This one is written at each start of a session, and it says it best.
    let last = json!({"type": "last-prompt", "lastPrompt": "ship it now", "sessionId": "s"});
    let doing = asked(&[last]);
    assert_eq!(doing.request, text("ship it now"));
    assert!(doing.tool.is_some());
}

#[test]
fn a_turn_that_was_stopped_runs_nothing() {
    for end in [
        typed(json!([{"type": "text", "text": "[Request interrupted by user for tool use]"}])),
        typed("<task-notification>\n<task-id>a</task-id></task-notification>"),
        with(typed("done"), json!({"origin": {"kind": "task-notification"}})),
    ] {
        let doing = claude(&[typed("ship it"), call("1", "Bash", json!({})), end]);
        assert_eq!((doing.request, doing.tool), (text("ship it"), None));
    }
}

#[test]
fn what_claude_code_says_as_the_model() {
    let synthetic = |words: &str, more: Value| {
        let message = json!({"model": "<synthetic>", "content": [{"type": "text", "text": words}],
            "usage": {"input_tokens": 0, "output_tokens": 0}});
        with(json!({"type": "assistant", "message": message}), more)
    };
    let lines = [
        words("Done."),
        synthetic("No response requested.", json!({})),
        synthetic("API Error: 529 Overloaded", json!({"isApiErrorMessage": true})),
    ];
    let doing = claude(&lines[..2]);
    assert_eq!(doing.reply, text("Done."));
    let doing = claude(&lines);
    assert_eq!(doing.reply, text("API Error: 529 Overloaded"));
    assert_eq!(doing.context, Some(Context { tokens: 42_003, window: None }));
}

#[test]
fn nobody_knows_how_full_an_emptied_context_is() {
    let boundary = json!({"type": "system", "subtype": "compact_boundary",
        "compactMetadata": {"trigger": "manual", "preTokens": 42_003}});
    let summary = with(typed("This session is being continued"), json!({"isCompactSummary": true}));
    let mut lines = vec![typed("go"), words("Done."), boundary, summary];
    let doing = claude(&lines);
    assert_eq!((doing.context, doing.request), (None, text("go")));
    lines.push(words("On with it."));
    assert_eq!(claude(&lines).context, Some(Context { tokens: 42_003, window: None }));
}

fn asks() -> Value {
    json!({"questions": [
        {"question": "Which database?", "header": "Database", "multiSelect": false, "options": [
            {"label": "Postgres", "description": "The one in production"},
            {"label": "SQLite", "description": "A file"}, {"description": "none"}]},
        {"question": "", "options": []},
        {"question": "And the port?", "header": "Port", "options": [{"label": "5432"}]},
    ]})
}

fn question_of_both() -> Option<Question> {
    let choices = vec!["Postgres".to_owned(), "SQLite".to_owned()];
    Some(Question { text: "Which database?".to_owned(), choices, others: 1 })
}

#[test]
fn a_question_stands_until_it_is_answered() {
    let lines = [typed("set it up"), call("1", "AskUserQuestion", asks())];
    let doing = claude(&lines);
    assert_eq!((doing.question, doing.tool), (question_of_both(), None));
    let answered = claude(&[&lines[..], &[result("1")]].concat());
    assert_eq!((answered.question, answered.tool), (None, None));
    let refused = claude(&[&lines[..], &[typed("[Request interrupted by user]")]].concat());
    assert_eq!((refused.question, refused.tool), (None, None));

    let lines = [
        event("user_message", json!({"message": "set it up"})),
        item(
            "function_call",
            json!({"name": "request_user_input", "call_id": "1",
            "arguments": asks().to_string()}),
        ),
    ];
    let doing = codex(&lines);
    assert_eq!((doing.question, doing.tool), (question_of_both(), None));
    let answer = item("function_call_output", json!({"call_id": "1", "output": "{}"}));
    assert_eq!(codex(&[&lines[..], &[answer]].concat()).question, None);
    // Nothing that can be shown as one.
    let other = call("1", "mcp__quiz__add", asks());
    assert_eq!(tool_of(&claude(&[other])), Some(("mcp__quiz__add", true)));
    assert_eq!(tool_of(&codex(&[runs("1", "quiz_add", asks())])), Some(("quiz_add", true)));
    let empty = call("1", "AskUserQuestion", json!({"questions": []}));
    assert_eq!(tool_of(&claude(&[empty])), Some(("AskUserQuestion", true)));
}

// Codex's lines, as its rollouts have them.

fn line(kind: &str, payload: Value) -> Value {
    json!({"timestamp": "2026-12-03T10:00:00.000Z", "type": kind, "payload": payload})
}

fn event(kind: &str, payload: Value) -> Value {
    line("event_msg", with(payload, json!({"type": kind})))
}

fn item(kind: &str, payload: Value) -> Value {
    line("response_item", with(payload, json!({"type": kind})))
}

fn runs(id: &str, name: &str, arguments: Value) -> Value {
    let arguments = arguments.to_string();
    item("function_call", json!({"name": name, "arguments": arguments, "call_id": id}))
}

fn meta() -> Value {
    line(
        "session_meta",
        json!({"id": "0199", "cwd": "/src/shop", "originator": "codex_cli_rs",
        "base_instructions": {"text": "You are Codex."}}),
    )
}

#[test]
fn what_codex_is_doing() {
    let environment = json!([{"type": "input_text", "text": "<environment_context>\n…"}]);
    let said = json!([{"type": "output_text", "text": "I found the race."}]);
    let usage = json!({"input_tokens": 41_000, "cached_input_tokens": 40_000,
        "output_tokens": 500, "total_tokens": 41_500});
    let total = json!({"total_tokens": 2_000_000});
    let info = json!({"last_token_usage": usage, "total_token_usage": total,
        "model_context_window": 258_400});
    let command = json!({"command": ["bash", "-lc", "make test\nmake lint"], "workdir": "/src"});
    let lines = [
        meta(),
        item("message", json!({"role": "user", "content": environment})),
        event("user_message", json!({"message": "fix the flaky login test"})),
        item("message", json!({"role": "assistant", "content": said})),
        event("agent_message", json!({"message": "I found the race."})),
        event("token_count", json!({"info": info, "rate_limits": null})),
        event("token_count", json!({"info": null, "rate_limits": {}})),
        runs("1", "shell", command),
    ];
    let doing = codex(&lines);
    assert_eq!(doing.request, text("fix the flaky login test"));
    assert_eq!(doing.reply, text("I found the race."));
    assert_eq!(tool_of(&doing), Some(("shell: make test", true)));
    assert_eq!(doing.folder, text("/src/shop"));
    assert_eq!(doing.context, Some(Context { tokens: 41_500, window: Some(258_400) }));
    assert_eq!((doing.title, doing.branch), (None, None));

    let output = item("function_call_output", json!({"call_id": "1", "output": "ok"}));
    let thinking = codex(&[&lines[..], &[output]].concat());
    assert_eq!(tool_of(&thinking), Some(("shell: make test", false)));
    // Older rollouts have the words only once, in the other way.
    let older = codex(&lines[..4]);
    assert_eq!(older.reply, text("I found the race."));
}

#[test]
fn a_turn_of_codexs_that_ended_runs_nothing() {
    for end in [
        event("turn_aborted", json!({"reason": "interrupted"})),
        event("task_complete", json!({"last_agent_message": null})),
        event("user_message", json!({"message": "now the docs"})),
        event("agent_message", json!({"message": "Done."})),
    ] {
        assert_eq!(codex(&[meta(), runs("1", "shell", json!({"command": "ls"})), end]).tool, None);
    }
    let note = event("user_message", json!({"message": "<environment_context>\n…"}));
    assert_eq!(codex(&[note]).request, None);
}

#[test]
fn codexs_tools_are_said_as_they_would_be_typed() {
    let shell = |command: Value| runs("1", "shell", json!({"command": command}));
    let patch = "*** Begin Patch\n*** Update File: src/login.rs\n@@\n-a\n+b\n*** End Patch\n";
    let action = json!({"type": "exec", "command": ["ls", "-la"]});
    for (line, words) in [
        (shell(json!(["ls", "-la"])), "shell: ls -la"),
        (shell(json!(["/bin/zsh", "-lc", "swift build"])), "shell: swift build"),
        (shell(json!(["pwsh.exe", "-NoProfile", "-Command", "dir"])), "shell: dir"),
        (shell(json!([r"C:\Windows\System32\cmd.exe", "/C", "dir"])), "shell: dir"),
        (shell(json!(["grep", "-c", "a"])), "shell: grep -c a"),
        (shell(json!("make")), "shell: make"),
        (shell(json!([])), "shell"),
        (runs("1", "exec_command", json!({"cmd": "swift build"})), "exec_command: swift build"),
        (runs("1", "update_plan", json!({})), "update_plan"),
        (runs("1", "view_image", json!({"path": "a.png"})), "view_image: a.png"),
        (item("function_call", json!({"name": "x", "arguments": "{"})), "x"),
        (item("function_call", json!({"arguments": {}})), "tool"),
        (
            item("custom_tool_call", json!({"name": "apply_patch", "input": patch})),
            "apply_patch: src/login.rs",
        ),
        (item("custom_tool_call", json!({"name": "js", "input": "1 + 1"})), "js: 1 + 1"),
        (
            item("local_shell_call", json!({"status": "completed", "action": action})),
            "shell: ls -la",
        ),
        (
            item("web_search_call", json!({"action": {"type": "search", "query": "a b"}})),
            "web_search: a b",
        ),
    ] {
        assert_eq!(tool_of(&codex(&[line])).map(|(words, _)| words), Some(words));
    }
}

#[test]
fn what_is_shown_hides_nothing_and_gives_nothing_away() {
    let key = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0");
    // Turned round, the end of a command would be read as its beginning.
    let command = format!("curl -H 'Authorization: Bearer {key}' \u{202e}https://a:b@x.org/\u{7}y");
    let split = format!("use gh\u{200b}p_{} for it\nplease", &key[4..]);
    let title = json!({"type": "ai-title", "aiTitle": format!("Rotate {key}")});
    let question = json!({"questions": [{"question": format!("Is {key} right?"),
        "options": [{"label": format!("{key}\u{2066}!")}]}]});
    let lines = [
        title,
        typed(split),
        words(&format!("export API_KEY={key}")),
        call("1", "Bash", json!({"command": command})),
        with(
            call("2", "AskUserQuestion", question),
            json!({"gitBranch": format!("\u{202e}{key}")}),
        ),
    ];
    let doing = claude(&lines);
    let shown = format!("{doing:?}");
    assert!(!shown.contains(&key[4..]), "{shown}");
    assert!(!shown.contains("a:b"), "{shown}");
    let unseen = ['\u{200b}', '\u{202e}', '\u{2066}', '\u{7}'];
    assert!(!shown.contains(unseen), "{shown}");
    assert_eq!(doing.request, text("use ghp_•••••• for it please"));
    assert_eq!(doing.reply, text("export API_KEY=••••••"));
    assert_eq!(doing.branch, text("ghp_••••••"));
    let choices = vec!["ghp_••••••!".to_owned()];
    let text = "Is ghp_•••••• right?".to_owned();
    assert_eq!(doing.question, Some(Question { text, choices, others: 0 }));
}

#[test]
fn long_words_are_cut() {
    let long = "ş".repeat(5_000);
    let doing =
        claude(&[typed(long.as_str()), words(&long), call("1", "Bash", json!({"command": long}))]);
    let length = |text: &str| text.chars().count();
    assert_eq!(length(&doing.request.unwrap()), 400);
    assert_eq!(length(&doing.reply.unwrap()), 400);
    assert_eq!(length(&doing.tool.unwrap().words), 160);
}

#[test]
fn a_folder_that_is_none_is_not_said() {
    let lines = [typed("go"), with(typed("on"), json!({"cwd": "shop"}))];
    assert_eq!(claude(&lines).folder, text("/src/shop"));
    let windows = [with(typed("go"), json!({"cwd": r"C:\src\shop"}))];
    assert_eq!(claude(&windows).folder, text(r"C:\src\shop"));
}

#[test]
fn a_log_is_read_only_where_it_grew() {
    let mut written = Written::new(Agent::Claude, &[typed("go")]);
    let noise = json!({"type": "progress", "pad": "x".repeat(1_000)});
    written.add(&vec![noise; 3_000]);
    let title = json!({"type": "ai-title", "aiTitle": "A title"});
    written.add(&[title, typed("ship it"), words("Yes."), call("1", "Bash", json!({}))]);
    let first = written.doing();
    let read = written.sessions.bytes();
    assert!(read < 10_000, "{read} bytes for what stands at the end");
    assert_eq!(first.request, text("ship it"));
    assert!(first.updated.is_some());

    assert_eq!(written.doing(), first);
    assert_eq!(written.sessions.bytes(), read, "nobody wrote to it");
    // A line that isn't whole says nothing yet.
    let line = format!("{}\n", words("It is out."));
    let (one, other) = line.as_bytes().split_at(40);
    written.write(one);
    assert_eq!(written.doing().reply, text("Yes."));
    assert_eq!(written.sessions.bytes(), read);
    written.write(other);
    let doing = written.doing();
    assert_eq!((doing.reply, doing.tool), (text("It is out."), None));
    assert_eq!((doing.title, doing.request), (text("A title"), text("ship it")));
    assert_eq!(written.sessions.bytes(), read + line.len() as u64);
}

#[test]
fn an_old_request_is_looked_for_but_not_for_ever() {
    let noise = json!({"type": "progress", "pad": "x".repeat(100_000)});
    let far = |megabytes: usize| {
        let mut written = Written::new(Agent::Claude, &[typed("go"), words("Yes.")]);
        written.add(&vec![noise.clone(); megabytes * 10]);
        written.add(&[call("1", "Bash", json!({}))]);
        (written.doing(), written.sessions.bytes())
    };
    let (doing, _) = far(6);
    assert_eq!(doing.request, text("go"));
    let (doing, read) = far(12);
    assert_eq!((doing.request.as_deref(), tool_of(&doing)), (None, Some(("Bash", true))));
    assert!(read < FARTHEST + 200_000, "{read}");

    // Whether it still runs may stand in what was passed over.
    let mut written = Written::new(Agent::Claude, &[typed("go"), call("1", "Bash", json!({}))]);
    assert!(written.doing().tool.is_some());
    written.add(&vec![noise; 120]);
    let doing = written.doing();
    assert_eq!((doing.request, doing.tool), (text("go"), None));
}

#[test]
fn another_file_in_its_place_is_another_session() {
    let mut written = Written::new(Agent::Claude, &[typed("one"), words("Yes.")]);
    assert_eq!(written.doing().reply, text("Yes."));
    let lines = [typed("not the one before"), typed("nor this"), typed("two")];
    let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
    fs::write(written.log(), lines).unwrap();
    assert!(fs::metadata(written.log()).unwrap().len() > written.sessions.bytes());
    let doing = written.doing();
    assert_eq!((doing.request, doing.reply), (text("two"), None));

    fs::remove_file(written.log()).unwrap();
    let log = written.log();
    assert_eq!(written.sessions.doing(Agent::Claude, &log, &NEVER), None);
    assert_eq!(written.sessions.doing(Agent::Claude, written.folder.path(), &NEVER), None);
}

#[test]
fn what_nobody_asks_for_any_more_is_forgotten() {
    let mut written = Written::new(Agent::Claude, &[typed("one")]);
    written.doing();
    let (log, read) = (written.log(), written.sessions.bytes());
    written.sessions.forget_all_but([log.as_path()]);
    written.doing();
    assert_eq!(written.sessions.bytes(), read);
    written.sessions.forget_all_but([]);
    written.doing();
    assert_eq!(written.sessions.bytes(), read * 2);
}

#[test]
fn told_to_stop_it_says_what_it_knew() {
    static NOW: AtomicBool = AtomicBool::new(true);
    let mut written = Written::new(Agent::Claude, &[typed("one")]);
    let log = written.log();
    assert_eq!(written.sessions.doing(Agent::Claude, &log, &NOW), None);
    written.doing();
    written.add(&[typed("two")]);
    let doing = written.sessions.doing(Agent::Claude, &log, &NOW).unwrap();
    assert_eq!(doing.request, text("one"));
    assert_eq!(written.doing().request, text("two"));
}

#[test]
fn an_empty_log_says_nothing() {
    let doing = claude(&[]);
    assert!(doing.is_empty());
    assert_eq!(doing, Doing::default());
    let junk = Written::new(Agent::Codex, &[json!(1), json!("a"), json!({"payload": 1})]).doing();
    assert!(junk.is_empty());
    assert!(!claude(&[typed("go")]).is_empty());
}

#[test]
fn codexs_session_in_a_folder_is_the_one_last_at_work() {
    let home = tempfile::tempdir().unwrap();
    let day = home.path().join("sessions/2026/12/03");
    fs::create_dir_all(&day).unwrap();
    let write = |name: &str, meta: Value, age: u64| {
        let path = day.join(format!("rollout-2026-12-03T10-00-00-{name}.jsonl"));
        fs::write(&path, format!("{}\n", line("session_meta", meta))).unwrap();
        let time = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
        OpenOptions::new().append(true).open(&path).unwrap().set_modified(time).unwrap();
        path
    };
    write("1", json!({"id": "1", "cwd": "/src/shop"}), 300);
    let newest = write("2", json!({"id": "2", "session_id": "2", "cwd": "/src/shop/"}), 200);
    // An agent that the session started, and somebody else's.
    write("3", json!({"id": "3", "session_id": "2", "cwd": "/src/shop"}), 100);
    write("4", json!({"id": "4", "cwd": "/src/shop/api"}), 50);
    let mut codex = Codex::new(vec![home.path().to_owned()]);
    assert_eq!(codex.newest_in("/src/shop"), Some(newest));
    assert_eq!(codex.newest_in("/src"), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// However the lines came, one at a time or all at once: [`doing`] reads
    /// them in every way.
    #[test]
    fn it_says_the_same_however_the_log_grew(kinds in prop::collection::vec(0..9u8, 0..12)) {
        let lines: Vec<Value> = kinds.iter().enumerate().map(|(place, kind)| {
            // Few enough that calls and answers meet.
            let id = (place / 2 % 3).to_string();
            match kind {
                0 => typed(format!("request {place}")),
                1 => words(&format!("reply {place}")),
                2 | 3 => call(&format!("{id}{}", kind % 2), "Bash", json!({"command": place.to_string()})),
                4 | 5 => result(&format!("{id}{}", kind % 2)),
                6 => typed(format!("<command-name>/model</command-name> {place}")),
                7 => typed("<local-command-stdout>ok</local-command-stdout>"),
                _ => json!({"type": "system", "subtype": "compact_boundary"}),
            }
        }).collect();
        claude(&lines);
    }
}
