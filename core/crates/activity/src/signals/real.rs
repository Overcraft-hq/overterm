//! On the computer itself: children of the test's own, and what they start.

use std::os::unix::process::ExitStatusExt;
use std::process::Command;

use super::*;
use crate::system::child::{Own, eventually};
use crate::system::here;

fn signals() -> Signals {
    Signals::here(std::process::id(), Started::default, true)
}

fn sleeps() -> Own {
    Own::start(Command::new("/bin/sleep").arg("60"))
}

fn ended_by(own: &mut Own) -> Option<i32> {
    own.0.wait().unwrap().signal()
}

const SENT: Answer = Answer::Sent { pinned: true };

/// Whatever the app's number is said to be. Going on is what harms nobody.
#[test]
fn this_process_is_never_sent_anything() {
    let own = here().process(std::process::id()).unwrap().id;
    let answer =
        Signals::here(0, Started::default, true).send(Signal::Continue, &Aim::new(own, None));
    assert_eq!(answer, Answer::Refused(Refusal::Overterm));
}

#[test]
fn a_child_is_stopped_goes_on_and_ends() {
    let (system, signals) = (here(), signals());
    let mut child = sleeps();
    let aim = child.aim(&*system);
    // Until the test says that it is its own.
    let answer = signals.send(Signal::Terminate, &aim);
    assert_eq!(answer, Answer::Refused(Refusal::Helper));
    signals.own(aim.id);
    assert_eq!(signals.send(Signal::Stop, &aim), SENT);
    let is_stopped = |is| eventually(|| child.process(&*system).is_stopped() == is);
    assert!(is_stopped(true));
    assert_eq!(signals.send(Signal::Continue, &aim), SENT);
    assert!(is_stopped(false));
    assert_eq!(signals.send(Signal::Stop, &aim), SENT);
    assert!(is_stopped(true));
    // It is stopped, and ends all the same.
    assert_eq!(signals.send(Signal::Terminate, &aim), SENT);
    assert_eq!(ended_by(&mut child), Some(15));
    assert_eq!(signals.send(Signal::Kill, &aim), Answer::Ended { now: None });
}

#[test]
fn one_that_ended_and_wasnt_collected_gets_nothing() {
    let (system, signals) = (here(), signals());
    let mut child = Own::start(Command::new("/bin/cat").arg("-"));
    let aim = child.aim(&*system);
    signals.own(aim.id);
    drop(child.0.stdin.take());
    assert!(eventually(|| child.process(&*system).is_zombie()));
    assert_eq!(signals.send(Signal::Terminate, &aim), Answer::Ended { now: None });
}

#[test]
fn a_child_that_became_another_program_gets_nothing() {
    let (system, signals) = (here(), signals());
    let script = "echo ready; read line; exec /bin/sleep 60";
    let mut child = Own::start(Command::new("/bin/sh").args(["-c", script]));
    child.says(6);
    let aim = child.aim(&*system);
    signals.own(aim.id);
    let pinned = system_control();
    let pinned = pinned.pin(aim.id.pid).unwrap();
    assert_eq!((pinned.path(), pinned.is_same()), (aim.path.clone(), Some(true)));
    child.tell("\n");
    assert!(eventually(|| system.identity(aim.id).path != aim.path));
    let answer = signals.send(Signal::Terminate, &aim);
    let Answer::RunsAnother { path: Some(path) } = answer else { panic!("{answer:?}") };
    assert!(path != aim.path.unwrap());
    if cfg!(target_os = "macos") {
        // This handle was on the program, not on the process.
        assert_eq!((pinned.path(), pinned.is_same()), (None, Some(false)));
        assert_eq!(pinned.send(Signal::Terminate), Err(Fault::Gone));
    }
    assert!(child.0.try_wait().unwrap().is_none());
}

fn system_control() -> Arc<dyn Control> {
    crate::system::control()
}

#[test]
fn a_shell_and_what_it_started_end_together() {
    let (system, signals) = (here(), signals());
    let script = "/bin/sleep 60 & /bin/sleep 60 & echo ready; wait";
    let mut child = Own::start(Command::new("/bin/sh").args(["-c", script]));
    child.says(6);
    let below = || {
        let all = system.processes().unwrap().into_iter().map(|listed| listed.process);
        all.filter(|process| process.parent == child.0.id()).collect::<Vec<_>>()
    };
    // Forked, and running the other program already.
    let is_sleep = |path: &str| path.ends_with("sleep") || path.ends_with("coreutils");
    let sleep = |process: &Process| system.identity(process.id).path.is_some_and(|p| is_sleep(&p));
    assert!(eventually(|| below().len() == 2 && below().iter().all(sleep)));
    let mut tree = vec![child.aim(&*system)];
    tree.extend(below().iter().map(|one| Aim::new(one.id, system.identity(one.id).path)));
    for aim in &tree {
        signals.own(aim.id);
    }
    let answers = signals.send_to_each(Signal::Terminate, &tree);
    assert!(answers.iter().all(|(_, answer)| *answer == SENT), "{answers:?}");
    assert_eq!(ended_by(&mut child), Some(15));
    assert!(eventually(|| tree.iter().all(|aim| {
        system.process(aim.id.pid).is_none_or(|now| now.id != aim.id || now.is_zombie())
    })));
}

#[test]
fn a_group_of_the_tests_own_is_interrupted() {
    use std::os::unix::process::CommandExt;

    let (system, signals) = (here(), signals());
    let script = "/bin/sleep 60 & echo ready; wait";
    let mut child = Own::start(Command::new("/bin/sh").args(["-c", script]).process_group(0));
    child.says(6);
    let aim = child.aim(&*system);
    let below = system.processes().unwrap().into_iter().map(|listed| listed.process);
    let below = below.filter(|one| one.parent == aim.id.pid).map(|one| one.id).collect::<Vec<_>>();
    assert_eq!(below.len(), 1);
    signals.own(aim.id);
    let send = || signals.send_to_group(Signal::Terminate, &aim, &below.iter().copied().collect());
    // One of them isn't the test's own yet.
    assert_eq!(send(), Answer::Refused(Refusal::Group));
    signals.own(below[0]);
    assert_eq!(send(), SENT);
    assert_eq!(ended_by(&mut child), Some(15));
    let is_gone =
        |now: Option<Process>| now.is_none_or(|now| now.id != below[0] || now.is_zombie());
    assert!(eventually(|| is_gone(system.process(below[0].pid))));
}

#[test]
fn a_childs_priority_is_set() {
    let (system, signals) = (here(), signals());
    let child = sleeps();
    let aim = child.aim(&*system);
    signals.own(aim.id);
    assert_eq!(signals.set_priority(Priority::Nice(7), &aim), SENT);
    assert_eq!(child.process(&*system).nice, 7);
    let answer = signals.set_priority(Priority::Nice(6), &aim);
    assert_eq!(answer, Answer::Refused(Refusal::NiceDown));
    if cfg!(target_os = "macos") {
        assert_eq!(signals.set_priority(Priority::Background, &aim), SENT);
        let priority = || system.usage(aim.id, None).and_then(|usage| usage.priority);
        assert_eq!(priority(), Some(4));
        assert_eq!(signals.set_priority(Priority::Normal, &aim), SENT);
        assert!(priority() > Some(4));
    }
}

/// It is no app: so it gets the signal that comes nearest.
#[test]
fn a_child_that_is_no_app_is_ended_by_a_signal() {
    let (system, signals) = (here(), signals());
    let mut child = sleeps();
    let aim = child.aim(&*system);
    signals.own(aim.id);
    assert_eq!(signals.quit(&aim, false), SENT);
    assert_eq!(ended_by(&mut child), Some(15));
}

/// Nothing is sent: that a handle is had of this user's processes only, and
/// that the first process is refused by whoever is asked.
#[test]
fn nobody_elses_process_is_held() {
    let control = system_control();
    if control.user() != crate::process::User::ROOT && cfg!(target_os = "macos") {
        assert!(control.pin(1).is_none());
    }
    assert_eq!(control.send(1, Signal::Continue), Err(Fault::Gone));
    assert_eq!(control.send_to_group(0, Signal::Continue), Err(Fault::Gone));
    assert_eq!(control.send(u32::MAX, Signal::Continue), Err(Fault::Gone));
    let first = control.process(1).unwrap().id;
    let answer = signals().send(Signal::Continue, &Aim::new(first, None));
    assert_eq!(answer, Answer::Refused(Refusal::System));
}
