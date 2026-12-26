//! What a search of a full scrollback costs: how long the terminal is held at
//! most, and the memory the matches take. `cargo run --release -p ghostty-vt
//! --example search`.

use ghostty_vt::{Options, SharedTerminal, Terminal};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What was timed.
#[derive(Default)]
struct Times(Vec<Duration>);

impl Times {
    fn time<R>(&mut self, run: impl FnOnce() -> R) -> R {
        let start = Instant::now();
        let answer = run();
        self.0.push(start.elapsed());
        answer
    }

    fn said(&self) -> String {
        let mut times: Vec<f64> = self.0.iter().map(|time| time.as_secs_f64() * 1e3).collect();
        times.sort_by(f64::total_cmp);
        let (last, count) = (times.last().copied().unwrap_or_default(), times.len());
        format!("{last:.2} ms at most of {count}, {:.2} in the middle", times[count / 2])
    }
}

/// In MB, of this program.
fn memory() -> f64 {
    let pid = std::process::id().to_string();
    let told = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid]).output();
    let told = told.map(|told| String::from_utf8_lossy(&told.stdout).trim().to_owned());
    told.ok().and_then(|kb| kb.parse::<f64>().ok()).unwrap_or_default() / 1024.0
}

fn search(shared: &SharedTerminal, text: &str, what: &str) {
    let before = memory();
    shared.with(|terminal| terminal.find(text)).expect("asked");
    let (mut step, mut choose, mut frame) = (Times::default(), Times::default(), Times::default());
    let begun = Instant::now();
    let mut steps = 0;
    let matches = loop {
        let matches = shared.with(|terminal| step.time(|| terminal.find_more()));
        // One is chosen while the rest is still read.
        if steps % 200 == 0 {
            shared.with(|terminal| choose.time(|| terminal.choose_older()));
        }
        if steps % 16 == 0 {
            shared.frame_with(|terminal| {
                frame.time(|| (terminal.chosen_start(), terminal.matches_in_view()))
            });
        }
        steps += 1;
        if matches.complete || begun.elapsed() > Duration::from_secs(20) {
            break matches;
        }
    };
    let took = begun.elapsed();
    // Read to its end, it is still asked now and then.
    let (mut after, mut wait) = (Times::default(), Times::default());
    for _ in 0..50 {
        wait.time(|| shared.with(|_| ()));
        shared.with(|terminal| after.time(|| terminal.find_more()));
        std::thread::sleep(Duration::from_millis(4));
    }
    println!("{text:?}, {what}: {matches:?} in {:.0} ms", took.as_secs_f64() * 1e3);
    println!("  a step: {}", step.said());
    println!("  a choice: {}", choose.said());
    println!("  for a frame: {}", frame.said());
    println!("  a step after the end: {}", after.said());
    println!("  waiting for the terminal: {}", wait.said());
    println!("  memory: {:.0} MB more", memory() - before);
    let begun = Instant::now();
    shared.with(|terminal| terminal.find("")).expect("ended");
    println!("  let go of in {:.1} ms", begun.elapsed().as_secs_f64() * 1e3);
}

fn main() {
    let options = Options {
        scrollback_lines: usize::MAX,
        scrollback_bytes: 50_000_000,
        ..Options::default()
    };
    let shared = SharedTerminal::new(&options).expect("a terminal");
    let line = |n: usize| format!("{n} here we see the tree, and the sea between the three\r\n");
    let block: String = (0..10_000).map(line).collect();
    for _ in 0..80 {
        shared.feed(block.as_bytes());
    }
    let (lines, held) = shared
        .with(|terminal: &mut Terminal| (terminal.scroll_position().total, terminal.memory()));
    println!("{lines} lines, {:.0} MB of them", held.lines as f64 / 1e6);
    for text in ["e", "between", "nowhere"] {
        search(&shared, text, "quiet");
    }
    let speed = |what: &str| {
        let begun = Instant::now();
        for _ in 0..40 {
            shared.feed(block.as_bytes());
        }
        let bytes = (block.len() * 40) as f64;
        println!(
            "{what}: {:.0} MB of output a second",
            bytes / 1e6 / begun.elapsed().as_secs_f64()
        );
    };
    speed("no search");
    for text in ["e", "nowhere"] {
        shared.with(|terminal| terminal.find(text)).expect("asked");
        while !shared.with(|terminal| terminal.find_more()).complete {}
        speed(text);
    }
    let on = Arc::new(AtomicBool::new(true));
    let (going, other) = (on.clone(), shared.clone());
    let writer = std::thread::spawn(move || {
        while going.load(Ordering::Relaxed) {
            other.feed(block.as_bytes());
        }
    });
    for text in ["e", "between"] {
        search(&shared, text, "more coming");
    }
    on.store(false, Ordering::Relaxed);
    writer.join().expect("written");
}
