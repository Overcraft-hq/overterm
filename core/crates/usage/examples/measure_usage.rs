//! What reading the agents' logs costs, on logs that are made up for it. It
//! never looks at anybody's own.
//!
//! ```text
//! cargo run --release -p overterm-usage --example measure_usage
//! … measure_usage make <folder>   makes them there, and leaves them
//! … measure_usage read <folder>   reads what `make` left, for a computer that
//!                                 was started again since
//! … measure_usage long            one transcript of 5 GB, nearly all of it one
//!                                 line, in a file that takes no such room
//! ```
#![allow(unsafe_code, reason = "memory is counted by the allocator, whose interface is unsafe")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use overterm_usage::Agent;
use overterm_usage::claude::Claude;
use overterm_usage::codex::Codex;
use overterm_usage::doing::Sessions;
use overterm_usage::places::Places;
use overterm_usage::spending::Spending;
use overterm_usage::totals::{Period, Totals};
use serde_json::json;

struct Counted;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is the system's own; only sizes are added up beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let held = HELD.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        MOST.fetch_max(held, Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

static NEVER: AtomicBool = AtomicBool::new(false);
/// Only a folder with this in it is read.
const MARK: &str = "made-up";

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => {
            let folder = tempfile::tempdir().expect("a folder");
            make(folder.path());
            read(folder.path());
        }
        ["make", folder] => make(Path::new(folder)),
        #[cfg(unix)]
        ["long"] => long(),
        ["read", folder] if Path::new(folder).join(MARK).exists() => read(Path::new(folder)),
        _ => eprintln!("nothing, or make or read and the folder that was made"),
    }
}

/// 400 MB of 400 of Claude Code's transcripts and 200 MB of 200 of Codex's
/// rollouts over 30 days, as many in each day. A few are long, most are short.
fn make(home: &Path) {
    let started = Instant::now();
    fs::create_dir_all(home).expect("a folder");
    let begin = Timestamp::now() - SignedDuration::from_hours(30 * 24);
    let noise =
        "a line of a tool's answer, \\\"quoted\\\", with some of a path in it /src/app/lib.rs ";
    let mut size = 0;
    for n in 0..600u64 {
        let is_claude = n % 3 != 0;
        let at = begin + SignedDuration::from_mins((n * 72) as i64);
        let path = if is_claude {
            home.join(format!(".claude/projects/-src-{}/{n:08}.jsonl", n % 40))
        } else {
            let day = at.strftime("%Y/%m/%d/rollout-%Y-%m-%dT%H-%M-%S");
            home.join(format!(".codex/sessions/{day}-{n:08}.jsonl"))
        };
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        let mut file = BufWriter::new(File::create(&path).expect("a log"));
        // One in twenty has half of it all.
        let bytes = if n % 20 < 2 { 5_500_000 } else { 500_000 };
        let (mut written, mut turn) = (0, 0u64);
        while written < bytes {
            // Ten seconds from one answer to the next.
            let when = at + SignedDuration::from_secs(turn as i64 * 10);
            let answer = noise.repeat(5 + (turn * 7919 % 90) as usize);
            let text = if is_claude {
                claude(n, turn, when, &answer)
            } else {
                codex(n, turn, when, &answer)
            };
            file.write_all(text.as_bytes()).expect("written");
            written += text.len();
            turn += 1;
        }
        size += written;
        let file = file.into_inner().expect("written");
        let last = SystemTime::UNIX_EPOCH + Duration::from_secs(at.as_second() as u64 + turn * 10);
        file.set_modified(last.min(SystemTime::now())).expect("dated");
    }
    fs::write(home.join(MARK), "").expect("written");
    println!("made {} in 600 files in {:.1?}", megabytes(size), started.elapsed());
}

fn claude(session: u64, turn: u64, at: Timestamp, answer: &str) -> String {
    let usage = json!({
        "input_tokens": 3, "cache_creation_input_tokens": 900 + turn, "cache_read_input_tokens": 90_000,
        "output_tokens": 300 + turn % 700, "cache_creation": {"ephemeral_1h_input_tokens": 900 + turn},
    });
    let block = |kind: &str| {
        let message = json!({
            "id": format!("msg_{session}_{turn}"), "model": "claude-opus-5", "role": "assistant",
            "content": [{"type": kind, "text": "some words of an answer"}], "usage": usage,
        });
        format!(
            "{{\"parentUuid\":\"{turn}\",\"cwd\":\"/src/{}\",\"sessionId\":\"{session:08}\",\"type\":\"assistant\",\"message\":{message},\"timestamp\":\"{at}\"}}\n",
            session % 40
        )
    };
    let result = format!(
        "{{\"parentUuid\":\"{turn}\",\"cwd\":\"/src/{}\",\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"tool_result\",\"content\":\"{answer}\"}}]}},\"timestamp\":\"{at}\"}}\n",
        session % 40
    );
    block("thinking") + &block("tool_use") + &result
}

fn codex(session: u64, turn: u64, at: Timestamp, answer: &str) -> String {
    let line = |kind: &str, payload: String| {
        format!("{{\"timestamp\":\"{at}\",\"type\":\"{kind}\",\"payload\":{payload}}}\n")
    };
    let usage = |n: u64| {
        json!({
            "input_tokens": 20_000 * n, "cached_input_tokens": 19_000 * n, "output_tokens": 300 * n,
            "reasoning_output_tokens": 100 * n, "total_tokens": 20_300 * n,
        })
    };
    let window = |used: u64, minutes: u64| {
        let resets = at.as_second() + minutes as i64 * 30;
        json!({"used_percent": used, "window_minutes": minutes, "resets_at": resets})
    };
    let mut text = String::new();
    if turn == 0 {
        let meta = json!({"id": format!("{session:08}"), "cwd": format!("/src/{}", session % 40)});
        text += &line("session_meta", meta.to_string());
    }
    if turn.is_multiple_of(10) {
        text += &line("turn_context", json!({"model": "gpt-5.6-sol"}).to_string());
    }
    let output = format!("{{\"type\":\"function_call_output\",\"output\":\"{answer}\"}}");
    text += &line("response_item", output);
    let count = json!({
        "type": "token_count",
        "info": {"total_token_usage": usage(turn + 1), "last_token_usage": usage(1)},
        "rate_limits": {"primary": window(turn % 100, 300), "secondary": window(40, 10_080), "plan_type": "plus"},
    });
    // Once for the answer and once for the limits.
    text + &line("event_msg", count.to_string()).repeat(2)
}

struct Readers {
    claude: Claude,
    codex: Codex,
}

impl Readers {
    fn new(home: &Path) -> Self {
        let places = Places::find(home, |_| None);
        Self { claude: Claude::new(places.claude), codex: Codex::new(places.codex) }
    }

    fn since(&mut self, days: i64) -> [Spending; 2] {
        let now = Timestamp::now();
        let since = now - SignedDuration::from_hours(24 * days);
        [self.claude.spending(since, now, &NEVER), self.codex.spending(since, now, &NEVER)]
    }

    fn measure(&mut self, what: &str, days: i64) {
        let before = [self.claude.work(), self.codex.work()];
        let held = HELD.load(Ordering::Relaxed);
        MOST.store(held, Ordering::Relaxed);
        let started = Instant::now();
        let found = self.since(days);
        let took = started.elapsed();
        let most = MOST.load(Ordering::Relaxed) - held;
        let after = [self.claude.work(), self.codex.work()];
        let read: u64 =
            after.iter().zip(before).map(|(after, before)| after.bytes - before.bytes).sum();
        let files: u64 =
            after.iter().zip(before).map(|(after, before)| after.files - before.files).sum();
        let replies: usize = found.iter().map(|it| it.replies().len()).sum();
        println!(
            "{what:<44} {took:>10.1?}  {files:>4} files  {:>9} read  {replies:>7} replies  {} at most",
            megabytes(read as usize),
            megabytes(most),
        );
    }
}

fn read(home: &Path) {
    let mut readers = Readers::new(home);
    readers.measure("a day, the first time", 1);
    readers.measure("a day, nothing written since", 1);
    readers.measure("30 days, after the day", 30);
    println!("held then: {}", megabytes(HELD.load(Ordering::Relaxed)));
    let mut readers = Readers::new(home);
    readers.measure("30 days, the first time", 30);
    readers.measure("30 days, nothing written since", 30);
    totals(&mut readers);
    let grown = longest(&home.join(".claude/projects"));
    let mut sessions = Sessions::default();
    doing(&mut sessions, &grown, "the first time");
    let mut file = OpenOptions::new().append(true).open(&grown).expect("a log");
    for turn in 1_000_000..1_000_003 {
        file.write_all(claude(1, turn, Timestamp::now(), "a few words").as_bytes())
            .expect("written");
    }
    doing(&mut sessions, &grown, "grown by nine lines");
    doing(&mut sessions, &grown, "nothing written since");
    readers.measure("30 days, one has grown by nine lines", 30);
    readers.measure("a day, after the 30", 1);
    let started = Instant::now();
    let quotas = readers.codex.quotas(Timestamp::now(), &NEVER);
    println!("Codex's limits, the first time: {:.1?}, {} found", started.elapsed(), quotas.len());
    let started = Instant::now();
    readers.codex.quotas(Timestamp::now(), &NEVER);
    println!("Codex's limits, again: {:.1?}", started.elapsed());
}

/// Nothing was asked in it and nothing said, so all of it is looked at.
fn doing(sessions: &mut Sessions, log: &Path, what: &str) {
    let before = sessions.bytes();
    let started = Instant::now();
    sessions.doing(Agent::Claude, log, &NEVER).expect("a log");
    let (took, read) = (started.elapsed(), sessions.bytes() - before);
    println!("what one session does, {what}: {took:.1?}, {} read", megabytes(read as usize));
}

/// What the pane shows of 30 days, with a checkout for each project.
fn totals(readers: &mut Readers) {
    let (now, zone) = (Timestamp::now(), TimeZone::system());
    let found = readers.since(30);
    let held = HELD.load(Ordering::Relaxed);
    let started = Instant::now();
    let totals = Totals::of(&found, Period::Month.start(now, &zone), now, &zone);
    let took = started.elapsed();
    let kept = HELD.load(Ordering::Relaxed) - held;
    println!("added up: {took:.1?}, {} held", megabytes(kept));
    let roots: Vec<String> = (0..40).map(|n| format!("/src/{n}")).collect();
    let started = Instant::now();
    let days = totals.by_day().len();
    let rows = [totals.by_project(&roots), totals.by_session(&roots), totals.by_model()];
    let took = started.elapsed();
    let [projects, sessions, models] = rows.map(|rows| rows.len());
    println!(
        "all four cuts: {took:.1?}, {days} days, {projects} projects, {sessions} sessions, {models} models"
    );
    let sum = totals.sum();
    println!("{} tokens, {}", sum.words(), sum.estimate().words().unwrap_or_default());
}

/// Another system would write the 5 GB.
#[cfg(unix)]
fn long() {
    let home = tempfile::tempdir().expect("a folder");
    let path = home.path().join(".claude/projects/-src/long.jsonl");
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    let now = Timestamp::now();
    let turns = |turns: std::ops::Range<u64>| -> String {
        turns.map(|turn| claude(1, turn, now, "a few words")).collect()
    };
    fs::write(&path, turns(0..100)).expect("written");
    let file = OpenOptions::new().append(true).open(&path).expect("a log");
    file.set_len(5 << 30).expect("made longer");
    (&file).write_all(("\n".to_owned() + &turns(100..200)).as_bytes()).expect("written");
    let mut readers = Readers::new(home.path());
    readers.measure("5 GB, both ends of it", 30);
    println!("lines passed over: {}", readers.claude.work().skipped);
    (&file).write_all(turns(200..201).as_bytes()).expect("written");
    readers.measure("and when it has grown by three lines", 30);
}

fn longest(projects: &Path) -> PathBuf {
    let folders = fs::read_dir(projects).expect("projects").flatten();
    let files =
        folders.flat_map(|folder| fs::read_dir(folder.path()).expect("a project").flatten());
    files
        .map(|file| file.path())
        .max_by_key(|path| fs::metadata(path).map_or(0, |it| it.len()))
        .expect("a log")
}

fn megabytes(bytes: usize) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}
