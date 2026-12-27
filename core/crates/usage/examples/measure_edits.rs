//! What it costs to find out why a checkout's files changed, on logs that are made up for
//! it: 1.7 GB, for as long as it runs. It never looks at anybody's own.
//!
//! ```text
//! cargo run --release -p overterm-usage --example measure_edits
//! ```

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use jiff::Timestamp;
use overterm_usage::edits::{Checkout, Edits};
use overterm_usage::places::Places;
use overterm_usage::reasons::{Changed, groups};
use serde_json::{Value, json};

static NEVER: AtomicBool = AtomicBool::new(false);
const CHECKOUT: &str = "/src/shop";

fn line(kind: &str, content: Value) -> Value {
    json!({"parentUuid": "a", "type": kind, "cwd": CHECKOUT, "timestamp": "2026-12-27T10:00:00Z",
        "message": {"role": kind, "model": "claude-opus-5-6", "content": content}})
}

/// What an agent does with a file: it says something, reads nine times 8 KB, and changes
/// it. The whole file is written down with the change.
fn step(n: usize) -> String {
    let call = |id: String, name: &str, input: Value| {
        line("assistant", json!([{"type": "tool_use", "id": id, "name": name, "input": input}]))
    };
    let answer = |id: String, text: &str| {
        line("user", json!([{"type": "tool_result", "tool_use_id": id, "content": text}]))
    };
    let mut lines =
        vec![line("assistant", json!([{"type": "text", "text": format!("Reason {}.", n / 3)}]))];
    for read in 0..9 {
        lines.push(call(format!("toolu_{n}r{read}"), "Bash", json!({"command": "cat a.rs"})));
        lines.push(answer(format!("toolu_{n}r{read}"), &"x \"y\"\n".repeat(1200)));
    }
    let file = format!("{CHECKOUT}/src/file{}.rs", n % 300);
    lines.push(call(format!("toolu_{n}"), "Edit", json!({"file_path": file, "new_string": "b"})));
    let mut done = answer(format!("toolu_{n}"), "The file has been updated.");
    let place = n * 7 % 900 + 1;
    done["toolUseResult"] = json!({"filePath": file, "originalFile": "let a = 1;\n".repeat(2000),
        "structuredPatch": [{"oldStart": place, "oldLines": 7, "newStart": place, "newLines": 9,
            "lines": ["-a", "+b"]}]});
    lines.push(done);
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// A session of so many megabytes, and its steps.
fn write(home: &Path, id: usize, mb: usize) -> PathBuf {
    let folder = home.join(".claude/projects/-src-shop");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("0199a1b2-0000-7000-8000-{id:012}.jsonl"));
    let mut file = BufWriter::new(File::create(&path).unwrap());
    let (mut written, mut n) = (0, 0);
    while written < mb << 20 {
        let step = step(id * 10_000 + n);
        file.write_all(step.as_bytes()).unwrap();
        (written, n) = (written + step.len(), n + 1);
    }
    path
}

fn main() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    for id in 1..60 {
        write(home, id, 10);
    }
    let long = write(home, 60, 1024);
    let mut edits = Edits::new(Places::find(home, |_| None));
    let mut made = |what: &str| {
        let (before, started) = (edits.bytes(), Instant::now());
        let checkout = Checkout { folder: CHECKOUT, worktrees: &[] };
        let found = edits.made(checkout, Timestamp::UNIX_EPOCH, &NEVER);
        println!(
            "{what}: {} edits of {} files in {:?}, {} KB read",
            found.files.values().map(Vec::len).sum::<usize>(),
            found.files.len(),
            started.elapsed(),
            (edits.bytes() - before) >> 10
        );
        found.files
    };
    made("the first time");
    let files = made("again");
    let mut file = OpenOptions::new().append(true).open(long).unwrap();
    file.write_all(step(999_999).as_bytes()).unwrap();
    made("after one more step");

    let heads: Vec<String> = (0..30).map(|n| format!("@@ -{0},3 +{0},5 @@", n * 30 + 1)).collect();
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    let changed: Vec<Changed> =
        files.keys().map(|file| Changed { file, hunks: Some(&heads) }).collect();
    let started = Instant::now();
    let found = groups(&changed, &files);
    println!("{} changes by {} reasons in {:?}", 30 * files.len(), found.len(), started.elapsed());
}
