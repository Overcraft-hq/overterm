//! Servers that die, hang, flood, or don't speak the protocol.

mod support;

use std::fs;
use std::time::{Duration, Instant};

use overterm_lsp::{Fault, Limits, Status};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Command, Environment, Processes, Run};
use support::{bench, bench_with, until};

fn short() -> Limits {
    Limits {
        answer: Duration::from_millis(300),
        start: Duration::from_millis(500),
        hung: Duration::from_millis(500),
        idle: Duration::from_millis(300),
        farewell: Duration::from_millis(400),
        ..Limits::default()
    }
}

/// Starting a program takes longer than that on a busy computer.
fn patient() -> Limits {
    Limits { start: support::LONG, ..short() }
}

#[test]
fn one_that_dies_is_started_again_once() {
    let arguments = ["die=textDocument/hover", "once=FILEdied"];
    let bench = bench(&arguments);
    let mut editor = bench.open("repo/a.go", "bad");
    until("bad", || editor.bad() == ["bad"]);
    let fault = editor.server.hover(0).wait().unwrap_err();
    assert_eq!(fault, Fault::Ended("exit code 3: fake: I can't go on".to_owned()));
    until("off", || editor.server.status() == Status::Off);
    assert!(editor.bad().is_empty());
    // What was typed meanwhile is in the text that it is opened with again.
    editor.put(3, "!");
    assert_eq!(editor.served(), "bad!");
    until("bad again", || editor.bad() == ["bad"]);
    assert_eq!(bench.starts(), 2);

    fs::remove_file(bench.path("died")).unwrap();
    assert!(matches!(editor.server.hover(0).wait(), Err(Fault::Ended(_))));
    until("failed", || matches!(editor.server.status(), Status::Failed(_)));
    editor.put(0, "x");
    assert_eq!(editor.server.hover(0).wait(), Err(Fault::NoServer));
    let other = bench.open("repo/b.go", "");
    assert_eq!(other.server.hover(0).wait(), Err(Fault::NoServer));
    assert_eq!(bench.starts(), 2);

    // Another program for it is another chance.
    bench.serve("go", &["utf8"]);
    fs::create_dir_all(bench.path("other/.git")).unwrap();
    assert_eq!(bench.open("other/a.go", "new").served(), "new");
}

#[test]
fn a_person_starts_one_again() {
    let bench = bench(&["die=textDocument/hover", "once=FILEdied"]);
    let mut editor = bench.open("repo/a.go", "bad");
    until("bad", || editor.bad() == ["bad"]);
    assert_eq!(editor.server.last_end(), None);
    // One that runs, and what is asked of it meanwhile.
    editor.server.restart();
    editor.put(3, "!");
    let folds = editor.server.folds();
    assert_eq!(folds.wait(), Ok(vec![]));
    until("another", || bench.starts() == 2 && editor.is_running());
    until("bad again", || editor.bad() == ["bad"]);
    assert_eq!(bench.told("textDocument/didOpen").len(), 2);
    assert_eq!(bench.told("exit").len(), 1);

    // One that was given up on, and says why in every checkout.
    let why = "exit code 3: fake: I can't go on";
    for _ in 0..2 {
        let _ = fs::remove_file(bench.path("died"));
        assert_eq!(editor.server.hover(0).wait(), Err(Fault::Ended(why.to_owned())));
    }
    until("failed", || editor.server.status() == Status::Failed(why.to_owned()));
    fs::create_dir_all(bench.path("other/.git")).unwrap();
    let other = bench.open("other/a.go", "");
    until("given up", || other.server.status() == Status::Failed(why.to_owned()));
    editor.server.restart();
    assert_eq!(editor.served(), "bad!");
    assert_eq!(editor.server.last_end().as_deref(), Some(why));
    assert_eq!(bench.starts(), 4);
    other.server.restart();
    assert_eq!(other.served(), "");
}

#[test]
fn one_that_hangs_is_started_again() {
    let bench = bench_with(&["mute"], short());
    let editor = bench.open("repo/a.go", "a");
    until("it starts", || bench.starts() == 1);
    bench.serve("go", &[]);
    editor.server.restart();
    assert_eq!(editor.server.status(), Status::Starting);
    assert_eq!(editor.served(), "a");
    assert_eq!(bench.starts(), 2);
}

#[test]
fn all_that_was_asked_is_answered_when_it_dies() {
    let arguments = ["silent=textDocument/hover", "die=textDocument/documentSymbol"];
    let bench = bench(&arguments);
    let editor = bench.open("repo/a.go", "a");
    let hovers: Vec<_> = (0..20).map(|_| editor.server.hover(0)).collect();
    let symbols = editor.server.symbols();
    let after = editor.server.folds();
    assert!(matches!(symbols.wait(), Err(Fault::Ended(_))));
    assert!(hovers.into_iter().all(|hover| matches!(hover.wait(), Err(Fault::Ended(_)))));
    assert!(matches!(after.wait(), Err(Fault::Ended(_))));
}

#[test]
fn one_that_says_nothing_is_given_up_on() {
    let bench = bench_with(&["mute"], short());
    let editor = bench.open("repo/a.go", "a");
    let begun = Instant::now();
    let fault = editor.server.hover(0).wait().unwrap_err();
    assert!(matches!(fault, Fault::Ended(_)), "{fault:?}");
    assert!(begun.elapsed() < Duration::from_secs(5));
    assert!(matches!(editor.server.hover(0).wait(), Err(Fault::Ended(_))));
    until("failed", || matches!(editor.server.status(), Status::Failed(_)));
    until("gone", || bench.processes.running().is_empty());
}

#[test]
fn a_program_that_isnt_there_fails_with_why() {
    let bench = bench(&[]);
    bench.servers.set_program("go", Some((bench.path("no/such/server"), vec![])));
    let editor = bench.open("repo/a.go", "a");
    assert!(matches!(editor.server.hover(0).wait(), Err(Fault::Ended(_) | Fault::NoServer)));
    editor.server.hover(0).wait().unwrap_err();
    until("failed", || matches!(editor.server.status(), Status::Failed(_)));
}

#[test]
fn a_question_has_a_limit_and_can_be_taken_back() {
    let bench = bench_with(&["silent=textDocument/hover"], patient());
    let mut editor = bench.open("repo/a.go", "a");
    assert_eq!(editor.server.hover(0).wait(), Err(Fault::TimedOut));
    let cancelled = || bench.told("$/cancelRequest").len();
    until("cancelled", || cancelled() == 1);

    let hover = editor.server.hover(0);
    until("asked", || bench.told("textDocument/hover").len() == 2);
    drop(hover);
    until("taken back", || cancelled() == 2);

    // The server goes on, and one taken back before it was written is never
    // asked.
    editor.put(0, "b");
    assert_eq!(editor.server.folds().wait(), Ok(vec![]));
    assert_eq!(cancelled(), 2);
}

#[test]
fn a_refusal_is_told_and_may_be_passing() {
    let answers = r#"{
        "textDocument/hover": {"error": {"code": -32801, "message": "content modified"}},
        "textDocument/rename": {"error": {"code": 0, "message": "no identifier found"}}
    }"#;
    let bench = bench(&["answers=FILEanswers"]);
    bench.write("answers", answers);
    let editor = bench.open("repo/a.go", "a");
    assert!(editor.server.hover(0).wait().unwrap_err().is_passing());
    let fault = editor.server.rename(0, "b").wait().unwrap_err();
    assert!(!fault.is_passing());
    assert_eq!(fault.to_string(), "no identifier found");
}

#[test]
fn what_isnt_the_protocols_is_passed_over() {
    let bench = bench(&["noise", "huge"]);
    let editor = bench.open("repo/a.go", "a");
    assert_eq!(editor.served(), "a");
    assert_eq!(editor.served(), "a");
    assert!(editor.server.log().contains(&"fake: here I am".to_owned()));
}

#[test]
fn one_that_stops_reading_is_ended() {
    let bench = bench_with(&["deaf"], patient());
    // More than a pipe holds.
    let editor = bench.open("repo/a.go", &"a".repeat(1 << 20));
    let fault = editor.server.hover(0).wait().unwrap_err();
    assert!(matches!(fault, Fault::Ended(_) | Fault::TimedOut), "{fault:?}");
    until("ended", || !editor.is_running());
    until("gone", || bench.processes.running().is_empty());
}

#[test]
fn one_that_asks_without_end_is_ended() {
    let bench = bench_with(&["flood", "deaf"], patient());
    let editor = bench.open("repo/a.go", "a");
    let begun = Instant::now();
    editor.server.hover(0).wait().unwrap_err();
    until("ended", || !editor.is_running());
    until("gone", || bench.processes.running().is_empty());
    assert!(begun.elapsed() < Duration::from_secs(15));
}

#[test]
fn typing_never_waits_for_a_server() {
    let bench = bench_with(&["deaf"], Limits { start: support::LONG, ..Limits::default() });
    let mut editor = bench.open("repo/a.go", &"a\n".repeat(1 << 20));
    until("running", || editor.is_running());
    let begun = Instant::now();
    for at in 0..2_000 {
        editor.put(at, "b");
    }
    // An unoptimised build, with all else that runs here.
    assert!(begun.elapsed() < Duration::from_secs(4), "{:?}", begun.elapsed());
}

#[test]
fn one_nobody_uses_ends_in_the_protocols_order() {
    let bench = bench_with(&[], patient());
    let editor = bench.open("repo/a.go", "a");
    editor.served();
    std::thread::sleep(Duration::from_millis(500));
    assert!(editor.is_running(), "a text is open");
    drop(editor);
    until("gone", || bench.processes.running().is_empty());
    let methods = bench.methods();
    assert_eq!(methods[methods.len() - 3..], ["textDocument/didClose", "shutdown", "exit"]);
    // And begins again.
    assert_eq!(bench.open("repo/b.go", "b").served(), "b");
    assert_eq!(bench.starts(), 2);
}

#[test]
fn nothing_is_left_when_the_app_ends() {
    let bench = bench(&[]);
    bench.serve("bash", &["child=FILEchild"]);
    let editors = [bench.open("repo/a.go", "a"), bench.open("repo/b.sh", "b")];
    editors.iter().for_each(|editor| drop(editor.served()));
    let child: u32 = fs::read_to_string(bench.path("child")).unwrap().parse().unwrap();
    assert!(is_there(child));
    let begun = Instant::now();
    bench.servers.shutdown();
    assert!(begun.elapsed() < Duration::from_secs(5));
    assert_eq!(bench.methods().iter().filter(|method| *method == "exit").count(), 2);
    until("the server's own program is gone", || !is_there(child));
    until("gone", || bench.processes.running().is_empty());
    assert_eq!(editors[0].server.hover(0).wait(), Err(Fault::NoServer));
    assert_eq!(bench.open("repo/c.go", "c").server.status(), Status::Off);
    assert_eq!(bench.starts(), 2);
}

#[test]
fn one_that_wont_end_is_ended() {
    for arguments in [&["stubborn"][..], &["stubborn", "silent=shutdown"], &["deaf"]] {
        let bench = bench_with(arguments, patient());
        let editor = bench.open("repo/a.go", "a");
        until("running", || editor.is_running());
        until("opened", || bench.methods().len() >= 2);
        let begun = Instant::now();
        bench.servers.shutdown();
        assert!(begun.elapsed() < Duration::from_secs(4), "{:?}", begun.elapsed());
        until("gone", || bench.processes.running().is_empty());
    }
}

/// `SIGTERM` too: what a shell ignores, the program it becomes ignores.
#[cfg(unix)]
#[test]
fn one_that_ignores_signals_is_killed() {
    let bench = bench_with(&[], patient());
    let script = format!("trap '' TERM HUP INT; exec '{}' stubborn", support::FAKE);
    let shell = ("/bin/sh".into(), vec!["-c".to_owned(), script]);
    bench.servers.set_program("go", Some(shell));
    let editor = bench.open("repo/a.go", "a");
    assert_eq!(editor.served(), "a");
    let begun = Instant::now();
    bench.servers.shutdown();
    assert!(begun.elapsed() < Duration::from_secs(4), "{:?}", begun.elapsed());
    until("gone", || bench.processes.running().is_empty());
}

#[test]
fn one_that_dies_and_leaves_its_pipes_held_is_seen() {
    let arguments = ["child=FILEchild", "die=textDocument/documentSymbol"];
    let bench = bench(&arguments);
    let editor = bench.open("repo/a.go", "a");
    let begun = Instant::now();
    assert!(matches!(editor.server.symbols().wait(), Err(Fault::Ended(_))));
    assert!(begun.elapsed() < Duration::from_secs(8), "{:?}", begun.elapsed());
    let child: u32 = fs::read_to_string(bench.path("child")).unwrap().parse().unwrap();
    until("its program is gone", || !is_there(child));
}

/// Whether a program runs, as the system's own tools say.
fn is_there(pid: u32) -> bool {
    let (program, arguments) = match cfg!(windows) {
        true => (
            format!("{}\\System32\\tasklist.exe", std::env::var("SystemRoot").unwrap()),
            vec!["/NH".to_owned(), "/FI".to_owned(), format!("PID eq {pid}")],
        ),
        false => ("/bin/ps".to_owned(), vec!["-p".to_owned(), pid.to_string()]),
    };
    let environment: Environment = std::env::vars_os().collect();
    let command = Command::new(program, environment).args(arguments);
    let processes = Processes::new(Guard::Nobody).unwrap();
    let said = processes.run(Run::new(command), &Cancel::new()).unwrap().stdout;
    String::from_utf8_lossy(&said).split_whitespace().any(|word| word == pid.to_string())
}

/// A provider came that nobody has said yes to: what runs may start it any moment.
#[test]
fn terraforms_is_ended_at_once_and_none_starts_until_it_may() {
    // Nor is it waited for.
    let limits = Limits { farewell: Duration::from_secs(600), ..Limits::default() };
    let bench = bench_with(&["silent=shutdown"], limits);
    bench.serve("terraform", &["silent=shutdown"]);
    let editor = bench.open("repo/live/main.tf", "a = 1");
    until("it runs", || editor.is_running());
    let go = bench.open("repo/a.go", "a");
    until("it runs", || go.is_running());
    let root = overterm_lsp::Servers::starts_providers_in(&bench.path("repo/live/main.tf"));
    let root = root.unwrap();
    bench.servers.hold_providers(&root);
    until("it is gone", || bench.processes.running().len() == 1);
    assert_eq!(editor.server.hover(0).wait(), Err(Fault::NoServer));
    until("it is off", || editor.server.status() == Status::Off);
    editor.server.restart();
    assert_eq!(editor.server.status(), Status::Off);
    let file = bench.path("repo/live/main.tf");
    assert!(bench.servers.open(&file, editor.buffer.text(), || {}).is_none());
    assert_eq!(bench.starts(), 2);
    assert!(go.is_running(), "another language's goes on");
    bench.servers.release_providers(&root);
    let again = bench.open_at(&file, "a = 1");
    assert_eq!(again.served(), "a = 1");
    assert_eq!(bench.starts(), 3);
}
