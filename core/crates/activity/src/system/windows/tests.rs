//! What only Windows says, on Windows itself.

use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::process::Command as Program;
use std::sync::Arc;

use super::Windows;
use crate::command::Command;
use crate::made::Bullets;
use crate::process::{Process, User};
use crate::signal::{Answer, Priority, Refusal, Signal};
use crate::signals::{Signals, Started};
use crate::sockets::Protocol;
use crate::system::child::{Own, eventually};
use crate::system::{System, Wants};

fn waits() -> Program {
    let mut program = Program::new("cmd.exe");
    program.args(["/d", "/q", "/c", "echo ready& set /p line="]);
    program
}

const BOTH: Wants = Wants { command: true, markers: true };

#[test]
fn the_list_has_this_process_as_it_is() {
    let windows = Windows::new();
    let all = windows.processes().unwrap();
    let mine = all.iter().find(|one| one.process.pid() == std::process::id()).unwrap();
    let read = windows.process(std::process::id()).unwrap();
    assert_eq!((mine.process.id, mine.process.parent), (read.id, read.parent));
    assert_eq!(mine.process.short_name.to_lowercase(), read.short_name.to_lowercase());
    assert!(mine.process.is_wholly_own(User::ME));
    let now = windows.now();
    assert!(read.id.start < now.clock && now.clock - read.id.start < 3_600_000_000);
    let usage = mine.usage.unwrap();
    assert!(usage.memory > 1 << 20 && usage.resident >= usage.memory && usage.threads > 0);
    // The kernel is nobody's to end, whoever this user is.
    let system = all.iter().find(|one| one.process.pid() == 4).unwrap();
    assert!(!system.process.is_own(User::ME) && !system.process.is_zombie());
    assert!(all.iter().all(|one| one.process.pid() != 0));
}

#[test]
fn a_childs_words_and_marks_are_read_and_no_other_entry() {
    let windows = Windows::new();
    let mut child =
        Own::start(waits().env("OVERTERM_TAB_ID", "pane-7").env("OVERTERM_MCP_TOKEN", "s3cret"));
    child.says(5);
    let process = child.process(&windows);
    assert_eq!(process.parent, std::process::id());
    let read = windows.arguments(process.id, BOTH);
    let command = Command::masked(read.command.unwrap(), None, &Bullets);
    assert!(command.text().ends_with("echo ready& set /p line="), "{}", command.text());
    assert_eq!(read.markers.unwrap().tab.as_deref(), Some("pane-7"));
    let path = windows.identity(process.id).path.unwrap().to_lowercase();
    assert!(path.ends_with(r"\cmd.exe"), "{path}");
}

/// Git's shell starts it outside of the terminal's job, and through a process
/// that is gone by then.
#[test]
fn what_gits_shell_left_is_known_by_its_mark_alone() {
    let bash = r"C:\Program Files\Git\bin\bash.exe";
    if !Path::new(bash).exists() {
        eprintln!("not checked: there is no Git here");
        return;
    }
    let windows = Windows::new();
    let tag = format!("test-{}", std::process::id());
    let ended = Program::new(bash)
        .args(["-c", "sleep 30 >/dev/null 2>&1 & exit 0"])
        .env("OVERTERM_TAB_ID", &tag)
        .status()
        .unwrap();
    assert!(ended.success());
    let marked = || -> Vec<Process> {
        let all = windows.processes().unwrap().into_iter().map(|listed| listed.process);
        all.filter(|process| process.is_own(User::ME) && !process.is_zombie())
            .filter(|process| {
                let wants = Wants { markers: true, ..Wants::default() };
                let markers = windows.arguments(process.id, wants).markers;
                markers.is_some_and(|markers| markers.tab.as_deref() == Some(&*tag))
            })
            .collect()
    };
    assert!(eventually(|| marked().iter().any(|one| one.short_name == "sleep.exe")));
    // It is the test's own, by a mark that nobody else has.
    let signals = signals();
    let left = marked();
    for process in &left {
        signals.own(process.id);
    }
    for process in left {
        let aim = crate::signal::Aim::new(process.id, windows.identity(process.id).path);
        let answer = signals.send(Signal::Kill, &aim);
        assert!(matches!(answer, Answer::Sent { .. } | Answer::Ended { .. }), "{answer:?}");
    }
    assert!(eventually(|| marked().is_empty()));
}

fn signals() -> Signals {
    Signals::here(std::process::id(), Started::default, true)
}

#[test]
fn a_child_is_ended_by_its_handle_and_by_nothing_else() {
    let (windows, signals) = (Windows::new(), signals());
    let mut child = Own::start(&mut waits());
    child.says(5);
    let aim = child.aim(&windows);
    assert_eq!(signals.send(Signal::Kill, &aim), Answer::Refused(Refusal::Helper));
    signals.own(aim.id);
    assert_eq!(signals.send(Signal::Terminate, &aim), Answer::Refused(Refusal::Missing));
    let sent = Answer::Sent { pinned: true };
    assert_eq!(signals.set_priority(Priority::Background, &aim), sent);
    let priority = || windows.usage(aim.id, None).unwrap().priority;
    assert_eq!(priority(), Some(4));
    assert_eq!(signals.set_priority(Priority::Normal, &aim), sent);
    assert_eq!(priority(), Some(8));
    assert_eq!(signals.send(Signal::Kill, &aim), sent);
    assert_eq!(child.0.wait().unwrap().code(), Some(137));
    assert_eq!(signals.send(Signal::Kill, &aim), Answer::Ended { now: None });
}

#[test]
fn its_sockets_are_told_and_everybody_elses() {
    let windows = Windows::new();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let id = windows.process(std::process::id()).unwrap().id;
    let mut sockets = windows.sockets();
    sockets.begin(&[id].into());
    let is_there = |others: Vec<crate::sockets::Foreign>| {
        others.iter().any(|one| one.socket.local_port == port && one.pid == Some(id.pid))
    };
    assert!(is_there(sockets.others()));
    assert!(sockets.read(id).unwrap().ports().contains(&port));
    assert!(!is_there(sockets.others()));
    assert_eq!(windows.is_taken(port, Protocol::Tcp), Some(true));
    drop(listener);
    assert!(eventually(|| windows.is_taken(port, Protocol::Tcp) == Some(false)));
}

#[test]
fn the_computer_says_how_it_is() {
    let windows: Arc<dyn System> = Arc::new(Windows::new());
    let counters = windows.counters().unwrap();
    assert!(!counters.cores.is_empty() && counters.cores.iter().all(|core| core.all > 0));
    assert!(counters.memory > 1 << 30 && counters.app > 0 && counters.app < counters.memory);
    assert!(counters.up.unwrap().as_secs() > 0 && counters.network.is_some());
    assert!(windows.user_name(User::ME).is_some_and(|name| !name.is_empty()));
}
