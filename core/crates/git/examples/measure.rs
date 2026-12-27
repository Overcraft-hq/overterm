//! How long git takes and how long its output takes to read, in a checkout
//! given by its path, and how much the read keeps:
//!
//! ```sh
//! cargo run --release -p overterm-git --example measure -- <checkout> [commits]
//! ```
//!
//! Only reads: status, numstat, the log, its graph, branches and tags.

use std::path::PathBuf;
use std::time::Instant;

use overterm_git::program::Git;
use overterm_git::{graph, log, refs, status};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Platform};

const APP: App = App { id: "overterm.measure.git", name: "Measure", folder: "measure-git" };

fn main() {
    let mut arguments = std::env::args().skip(1);
    let checkout = PathBuf::from(arguments.next().expect("a checkout's path"));
    let commits: usize =
        arguments.next().map_or(5_000, |it| it.parse().expect("a number of commits"));
    let platform = Platform::the_persons(APP).expect("the platform");
    let processes = Processes::new(Guard::Nobody).expect("processes");
    let git = Git::new(&processes, &platform.environment()).expect("git");
    let run = |what: &str, arguments: &[&str]| {
        let started = Instant::now();
        let output = git
            .run(&checkout, arguments, &Cancel::new())
            .unwrap_or_else(|error| panic!("{what}: {error}"));
        (output.text, started.elapsed())
    };
    let report = |what: &str,
                  bytes: usize,
                  ran: std::time::Duration,
                  read: std::time::Duration,
                  items: usize| {
        println!(
            "{what:<10} {items:>7} items  {:>9.1} KB  git {:>7.1} ms  read {:>7.2} ms",
            bytes as f64 / 1024.0,
            ms(ran),
            ms(read)
        );
    };

    let (text, ran) = run("status", &["status", "--porcelain=v1", "-z"]);
    let started = Instant::now();
    let files = status::porcelain(&text);
    report("status", text.len(), ran, started.elapsed(), files.len());

    let (text, ran) = run("numstat", &["diff", "--numstat", "-z", "HEAD"]);
    let started = Instant::now();
    let counts = status::numstat(&text);
    report("numstat", text.len(), ran, started.elapsed(), counts.len());

    let arguments = log::arguments(commits, true, 0);
    let (text, ran) = run("log", &arguments.iter().map(String::as_str).collect::<Vec<_>>());
    let started = Instant::now();
    let history = log::parse(&text);
    report("log", text.len(), ran, started.elapsed(), history.len());

    let started = Instant::now();
    let rows = graph::rows(&history, 6);
    report("graph", 0, std::time::Duration::ZERO, started.elapsed(), rows.len());

    let arguments = refs::branch_arguments(true);
    let (text, ran) = run("branches", &arguments.iter().map(String::as_str).collect::<Vec<_>>());
    let started = Instant::now();
    let branches = refs::branches(&text);
    report("branches", text.len(), ran, started.elapsed(), branches.len());

    let arguments = refs::tag_arguments(200);
    let (text, ran) = run("tags", &arguments.iter().map(String::as_str).collect::<Vec<_>>());
    let started = Instant::now();
    let tags = refs::tags(&text);
    report("tags", text.len(), ran, started.elapsed(), tags.len());

    let kept: usize = history
        .iter()
        .map(|commit| {
            commit.sha.len() + commit.subject.len() + commit.body.len() + commit.author.len() + 64
        })
        .sum();
    println!("the log's commits keep about {:.1} MB", kept as f64 / 1_048_576.0);
}

fn ms(duration: std::time::Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}
