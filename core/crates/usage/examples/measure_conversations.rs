//! What a list of conversations costs where there are many, and reading one back, on
//! logs that are made up for it: 1.7 GB, for as long as it runs. It never looks at
//! anybody's own.
//!
//! ```text
//! cargo run --release -p overterm-usage --example measure_conversations
//! ```

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use overterm_usage::conversations::Conversations;
use overterm_usage::places::Places;
use overterm_usage::{Agent, doing};
use serde_json::{Value, json};

static NEVER: AtomicBool = AtomicBool::new(false);

/// `mb` megabytes of a conversation: a request, and after it so many of an agent's
/// steps, each with an answer of 8 KB.
fn write(path: &Path, minute: u64, mb: usize, first: &[Value], step: &[Value], last: &[Value]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = BufWriter::new(File::create(path).unwrap());
    let text = |lines: &[Value]| lines.iter().map(|line| format!("{line}\n")).collect::<String>();
    file.write_all(text(first).as_bytes()).unwrap();
    // One after another, for what is measured to be what reading them takes.
    let step = text(step);
    for _ in 0..((mb << 20) / step.len()).max(1) {
        file.write_all(step.as_bytes()).unwrap();
    }
    file.write_all(text(last).as_bytes()).unwrap();
    let file = file.into_inner().unwrap();
    let at = Duration::from_secs(1_798_000_000 + minute * 60);
    file.set_modified(SystemTime::UNIX_EPOCH + at).unwrap();
}

fn claude(home: &Path, n: usize, folder: &str, mb: usize) {
    let line = |kind: &str, content: Value| {
        json!({"parentUuid": "a", "type": kind, "cwd": folder, "timestamp": "2026-12-27T10:00:00Z",
            "message": {"role": kind, "model": "claude-opus-5-6", "content": content}})
    };
    let call =
        json!([{"type": "tool_use", "id": "1", "name": "Bash", "input": {"command": "make"}}]);
    let answer = json!([{"type": "tool_result", "tool_use_id": "1", "content": "x ".repeat(4096)}]);
    let project = folder.replace(['/', '.'], "-");
    let path =
        home.join(format!(".claude/projects/{project}/0199a1b2-0000-7000-8000-{n:012}.jsonl"));
    let step = [line("assistant", call), line("user", answer)];
    let asked = |text: &str| line("user", json!(text));
    // Every other one was asked something since, and has a title.
    let last = [json!({"type": "ai-title", "aiTitle": format!("Work {n}")}), asked("and the docs")];
    let last = if n.is_multiple_of(2) { &last[..] } else { &[] };
    write(&path, n as u64, mb, &[asked("make it green")], &step, last);
}

fn codex(home: &Path, n: usize, folder: &str) {
    let line = |kind: &str, payload: Value| json!({"timestamp": "2026-12-27T10:00:00Z", "type": kind, "payload": payload});
    let id = format!("0199a1b2-0000-7000-9000-{n:012}");
    let path = format!(
        ".codex/sessions/2026/{:02}/{:02}/rollout-2026-12-27T10-00-00-{id}.jsonl",
        n % 12 + 1,
        n % 28 + 1
    );
    // The first line has all that the model was told.
    let told = json!({"text": "You are an agent. ".repeat(1500)});
    let meta = json!({"id": id, "cwd": folder, "base_instructions": told});
    let asked = line("event_msg", json!({"type": "user_message", "message": "make it green"}));
    let output =
        json!({"type": "function_call_output", "call_id": "1", "output": "x ".repeat(4096)});
    let step = [line("response_item", output)];
    write(&home.join(path), n as u64, 0, &[line("session_meta", meta), asked], &step, &[]);
}

fn main() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    // A year's: 1,500 of Claude Code's in 30 checkouts, one of them with 300, and
    // 3,000 of Codex's, 300 of them there.
    for n in 0..300 {
        claude(home, n, "/src/shop", 1);
    }
    for n in 300..1500 {
        claude(home, n, &format!("/src/other{}", n % 29), 0);
    }
    for n in 0..3000 {
        codex(home, n, if n % 10 == 0 { "/src/shop" } else { "/src/other" });
    }
    claude(home, 5000, "/src/shop", 1024);
    let mut conversations = Conversations::new(Places::find(home, |_| None));
    let mut list = |what: &str, folder: &str, most| {
        let (before, started) = (conversations.bytes(), Instant::now());
        let found = conversations.list(&[folder.to_owned()], most, &NEVER);
        println!(
            "{what}: {} in {:?}, {} KB of their ends",
            found.conversations.len(),
            started.elapsed(),
            (conversations.bytes() - before) >> 10
        );
        found.conversations
    };
    list("the first page", "/src/shop", 60);
    list("again", "/src/shop", 60);
    list("one page more", "/src/shop", 120);
    list("another checkout", "/src/other3", 60);
    list("all of them", "/src", 10_000);
    let found = list("all of one checkout", "/src/shop", 10_000);

    let mut claudes = found.iter().filter(|it| it.agent == Agent::Claude).map(|it| &it.log);
    for what in ["a gigabyte", "a megabyte"] {
        let log = claudes.next().unwrap();
        let started = Instant::now();
        let page = doing::page(Agent::Claude, log, None, &NEVER).unwrap().unwrap();
        println!("the last page of {what}: {} turns in {:?}", page.turns.len(), started.elapsed());
    }
}
