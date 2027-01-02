//! What only Linux says.

use std::net::{Ipv4Addr, TcpListener};
use std::process::Command as Program;

use super::Linux;
use crate::command::Command;
use crate::made::Bullets;
use crate::process::User;
use crate::system::child::{Own, eventually};
use crate::system::{System, Wants};

#[test]
fn another_users_process_says_what_it_uses_and_not_what_it_is() {
    let linux = Linux::new();
    if linux.user() == User::ROOT {
        return;
    }
    let first = linux.process(1).unwrap();
    assert!(!first.is_own(linux.user()) && !first.is_wholly_own(linux.user()));
    let usage = linux.usage(first.id, None).unwrap();
    assert!(usage.cpu > 0 && usage.resident > 0);
    assert_eq!((usage.disk_read, usage.disk_written), (None, None));
    let identity = linux.identity(first.id);
    assert!(identity.path.is_none() && identity.name.is_some_and(|name| !name.is_empty()));
    assert!(linux.folder(first.id).is_none() && linux.open(first.id, true).is_none());
    assert!(
        linux.arguments(first.id, Wants { markers: true, ..Wants::default() }).markers.is_none()
    );
    assert!(linux.sockets().read(first.id).is_none());
    // What it reads and writes itself is told of one's own.
    let own = linux.process(std::process::id()).unwrap();
    assert!(linux.usage(own.id, None).unwrap().disk_read.is_some());
}

#[test]
fn a_listener_that_nobody_was_found_for_is_told_with_its_user() {
    let linux = Linux::new();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let id = linux.process(std::process::id()).unwrap().id;
    let mut sockets = linux.sockets();
    sockets.begin(&[id].into());
    let found = |others: Vec<crate::sockets::Foreign>| {
        others.into_iter().find(|one| one.socket.local_port == port)
    };
    // Before its holder was read.
    let other = found(sockets.others()).unwrap();
    assert_eq!((other.pid, other.user), (None, Some(linux.user())));
    assert!(sockets.read(id).unwrap().ports().contains(&port));
    assert!(found(sockets.others()).is_none());
    assert_eq!(linux.is_taken(port, crate::sockets::Protocol::Tcp), Some(true));
    drop(listener);
    assert!(eventually(|| linux.is_taken(port, crate::sockets::Protocol::Tcp) == Some(false)));
}

#[test]
fn a_program_is_named_by_its_file_and_not_by_its_thread() {
    let linux = Linux::new();
    let child = Own::start(Program::new("/bin/sh").args([
        "-c",
        "echo a-title-of-its-own-that-is-long > /proc/$$/comm; echo ready; read line",
    ]));
    let mut child = child;
    child.says(6);
    let process = child.process(&linux);
    assert_eq!(process.short_name, "a-title-of-its-");
    let identity = linux.identity(process.id);
    assert!(identity.name.is_none() && identity.path.is_some_and(|path| path.starts_with("/")));
    let read = linux.arguments(process.id, Wants { command: true, ..Wants::default() });
    let command = Command::masked(read.command.unwrap(), None, &Bullets);
    assert!(command.text().ends_with("read line"), "{}", command.text());
}

#[test]
fn every_thread_gets_the_priority() {
    use crate::signal::Priority;
    use crate::system::control::Control;

    let linux = Linux::new();
    // This process itself: a test's threads are at hand.
    let (stop, wait) = std::sync::mpsc::channel::<()>();
    let (say, said) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        say.send(rustix::thread::gettid().as_raw_nonzero().get()).unwrap();
        let _ = wait.recv();
    });
    let number = said.recv().unwrap();
    let nice = |thread: i32| {
        let text = std::fs::read(format!("/proc/self/task/{thread}/stat")).unwrap();
        super::text::Stat::read(&text).unwrap().nice
    };
    let before = nice(number);
    linux.set_priority(std::process::id(), Priority::Nice(before + 1)).unwrap();
    assert_eq!(nice(number), before + 1);
    drop(stop);
    thread.join().unwrap();
}
