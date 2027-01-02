//! The scenarios in a real window (`src/e2e_window.rs`): this program starts
//! the app once for each, `OVERTERM_E2E_ONE` naming it, and reads what it
//! says. By default those that need a real window (`.window()`) and run on
//! this system; `OVERTERM_E2E=<words>` picks others (`app`, `docker::engine`,
//! `default` — what runs without a screen by default, as CI does —, `*`), the
//! ones without a screen too, which then run in a real window. What it reads is
//! said as it comes, not held as a test's output is, so a run shows which
//! scenarios ran and where one stands (`E2E PASS…`, `E2E FAIL…`). Only
//! with `--features e2e` (`cargo test -p overterm-app --features e2e --test
//! window`), on a screen: on Linux a virtual one (`xvfb-run`).

use std::io::{BufRead as _, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use overterm_e2e::{Needs, System, areas, runner};

/// A line to the test's own output, not the one libtest holds back.
macro_rules! say {
    ($($it:tt)*) => {{
        use std::io::Write as _;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, $($it)*);
        let _ = out.flush();
    }};
}

/// How long one scenario's app may take, start to quit.
const ONE_WITHIN: Duration = Duration::from_secs(300);

#[test]
fn scenarios_in_a_real_window() {
    let all = areas::all();
    let words = std::env::var("OVERTERM_E2E").ok();
    let picked = runner::select(&all, words.as_deref().unwrap_or("*"), System::here(), true)
        .expect("the words name scenarios");
    let picked: Vec<_> = match words {
        Some(_) => picked,
        None => picked.into_iter().filter(|it| it.needs() == Needs::Window).collect(),
    };
    let mut failed = Vec::new();
    for scenario in &picked {
        let name = scenario.full_name();
        let failures = one(&name);
        if failures > 0 {
            failed.push((name, failures));
        }
    }
    say!("E2E DONE {}", failed.iter().map(|(_, it)| it).sum::<usize>());
    assert!(failed.is_empty(), "{failed:?}");
}

/// One scenario's app, started and read until it ends: how many checks failed.
fn one(name: &str) -> usize {
    // Its run's folder, removed once it has gone.
    let root = tempfile::Builder::new().prefix("ot-e2e-").tempdir().expect("a folder");
    let failures = started(name, root.path());
    remove(root);
    failures
}

/// The folder gone, once what the app started has ended too: its shells are
/// ended by its warden after it, and write their history as they go.
fn remove(root: tempfile::TempDir) {
    let path = root.keep();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if std::fs::remove_dir_all(&path).is_ok() && !path.exists() {
            return;
        }
    }
    say!("E2E INFO the run's folder stays: {}", path.display());
}

fn started(name: &str, root: &std::path::Path) -> usize {
    let mut app = Command::new(env!("CARGO_BIN_EXE_overterm-app"))
        .env("OVERTERM_E2E_ONE", name)
        .env("OVERTERM_E2E_ROOT", root)
        // Its children too, and an Overterm among them.
        .env("OVERTERM_ISOLATED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the app starts");
    let (lines, said) = mpsc::channel();
    let stdout = app.stdout.take().expect("its output");
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = lines.send(line);
        }
    });
    let deadline = Instant::now() + ONE_WITHIN;
    let mut done = None;
    while done.is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        match said.recv_timeout(left) {
            Ok(line) => {
                done = line.strip_prefix("E2E DONE ").and_then(|it| it.trim().parse().ok());
                // Its own count is this run's, said once at the end.
                if done.is_none() {
                    say!("{line}");
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                say!("E2E FAIL {name}: it ends within {ONE_WITHIN:?}");
                // This one, by its own pid: nothing else.
                let _ = app.kill();
                let _ = app.wait();
                return 1;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // It quits once it has said: a while for that, then it is ended.
    let quit = Instant::now() + Duration::from_secs(20);
    while Instant::now() < quit {
        if app.try_wait().ok().flatten().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if app.try_wait().ok().flatten().is_none() {
        say!("E2E FAIL {name}: it quits once done");
        let _ = app.kill();
        let _ = app.wait();
        return done.unwrap_or(0) + 1;
    }
    done.unwrap_or_else(|| {
        let status = app.wait().map(|it| it.to_string()).unwrap_or_default();
        say!("E2E FAIL {name}: it ended without saying how it went ({status})");
        1
    })
}
