//! What becomes of the children when the app goes: a program of ours is
//! started as the app, and killed.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use overterm_platform::process::{ProcessId, Signal};

const HELPER: &str = env!("CARGO_BIN_EXE_overterm-platform-helper");

#[track_caller]
fn eventually(what: &str, is_it: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_it() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn app(folder: &Path, how: &str) -> Child {
    Command::new(HELPER).arg(how).arg(folder).spawn().unwrap()
}

fn named(folder: &Path, name: &str) -> Option<ProcessId> {
    ProcessId::of(fs::read_to_string(folder.join(name)).ok()?.trim().parse().ok()?)
}

const ENDS: [&str; 6] = ["plain", "stubborn", "orphan", "stray", "suspended", "shell"];
const STAYS: [&str; 2] = ["nohup", "detached"];

/// The ids are read while all run: a number may be given out again after.
fn ids(folder: &Path, names: &[&str]) -> Vec<(String, ProcessId)> {
    names.iter().map(|name| ((*name).to_owned(), named(folder, name).expect(name))).collect()
}

fn check(folder: &Path, ends: &[(String, ProcessId)], stays: &[(String, ProcessId)]) {
    for (name, id) in ends {
        eventually(&format!("{name} ends"), || !id.is_running());
    }
    std::thread::sleep(Duration::from_millis(300));
    for (name, id) in stays {
        assert!(id.is_running(), "{name} stays");
        assert!(id.signal_session(Signal::Kill) || name == "nohup");
        end(*id);
    }
    assert!(!folder.join("held-ran").exists(), "what was held never ran");
}

fn end(id: ProcessId) {
    use rustix::process::{Pid, Signal, kill_process};
    if id.is_running() {
        let _ = kill_process(Pid::from_raw(id.pid().cast_signed()).unwrap(), Signal::KILL);
    }
}

#[test]
fn a_killed_app_leaves_nothing_but_the_detached() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app(folder.path(), "app");
    eventually("ready", || folder.path().join("ready").exists());
    let (mut ends, stays) = (ids(folder.path(), &ENDS), ids(folder.path(), &STAYS));
    ends.extend(ids(folder.path(), &["held"]));
    app.kill().unwrap();
    app.wait().unwrap();
    check(folder.path(), &ends, &stays);
}

#[test]
fn a_quitting_app_leaves_nothing_but_the_detached() {
    let folder = tempfile::tempdir().unwrap();
    // It quits at once when ready, so the numbers are looked at after: only
    // that nothing by them runs any more.
    let mut app = app(folder.path(), "quitting-app");
    assert!(app.wait().unwrap().success());
    for name in ENDS.iter().chain(&["held"]) {
        eventually(name, || named(folder.path(), name).is_none());
    }
    let stays = ids(folder.path(), &STAYS);
    check(folder.path(), &[], &stays);
}

/// Whatever it was doing when it was killed.
#[test]
fn an_app_killed_while_it_starts_children_leaves_none() {
    use std::io::BufRead;
    // A number of seconds nobody else sleeps.
    let marker = format!("9{:08}", std::process::id());
    let left = || {
        let list = Command::new("/bin/ps").args(["-axo", "args="]).output().unwrap();
        String::from_utf8_lossy(&list.stdout).lines().filter(|line| line.contains(&marker)).count()
    };
    for round in 0..40_u64 {
        let mut app = Command::new(HELPER)
            .args(["storm", &marker])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // Said once some are there.
        let mut begun = String::new();
        std::io::BufReader::new(app.stdout.take().unwrap()).read_line(&mut begun).unwrap();
        assert_eq!(begun.trim(), "begun");
        std::thread::sleep(Duration::from_micros(round * 700));
        app.kill().unwrap();
        app.wait().unwrap();
        eventually("all of them ended", || left() == 0);
    }
}

#[test]
fn a_killed_warden_is_made_again_and_told_of_all() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = app(folder.path(), "killed-warden");
    eventually("ready", || folder.path().join("ready").exists());
    let ends = ids(folder.path(), &["before", "after"]);
    app.kill().unwrap();
    app.wait().unwrap();
    for (name, id) in ends {
        eventually(&name, || !id.is_running());
    }
}
