use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::made::{Computer, Done, ME, Program};
use crate::process::{Os, User, Users};
use crate::system::System;

const APP: u32 = 100;

/// Overterm (100) with a pane, whose login (200) isn't the person's, its shell
/// (300) and a program (400); one of Overterm's own (210) with a child (220);
/// and one elsewhere (500).
fn computer() -> Computer {
    let computer = Computer::new(Os::Mac);
    computer.add(Program::new(1, 0, "launchd").root());
    for (pid, parent, name) in [
        (APP, 1, "Overterm"),
        (300, 200, "zsh"),
        (400, 300, "server"),
        (210, APP, "kubectl"),
        (220, 210, "plugin"),
        (500, 1, "daemon"),
    ] {
        computer.add(Program::new(pid, parent, name));
    }
    computer.add(setuid(Program::new(200, APP, "login")));
    computer
}

/// Root's, started by the person.
fn setuid(mut program: Program) -> Program {
    program.process.users = Users { effective: User::ROOT, real: ME, saved: User::ROOT };
    program
}

fn started() -> Started {
    Started { panes: [Id::new(200, 200_000)].into(), groups: HashSet::new() }
}

fn signals(computer: &Computer) -> Signals {
    Signals::made(computer, APP, started, false)
}

fn isolated(computer: &Computer) -> Signals {
    Signals::made(computer, APP, started, true)
}

fn with_groups<const N: usize>(computer: &Computer, groups: [u32; N]) -> Signals {
    Signals::made(computer, APP, move || Started { groups: groups.into(), ..started() }, false)
}

fn aim(pid: u32, name: &str) -> Aim {
    Aim::new(Id::new(pid, u64::from(pid) * 1_000), Some(format!("/opt/acme/bin/{name}")))
}

fn add(computer: &Computer, program: Program) -> Aim {
    let path = program.path.clone();
    Aim::new(computer.add(program), path)
}

/// Another process, that got `pid` once the one before had ended.
fn stranger(pid: u32, name: &str) -> Program {
    let mut program = Program::new(pid, 1, name);
    program.process.id = Id::new(pid, 9_000_000);
    program
}

const SENT: Answer = Answer::Sent { pinned: true };
const BY_NUMBER: Answer = Answer::Sent { pinned: false };
const ENDED: Answer = Answer::Ended { now: None };

fn ended(now: &str) -> Answer {
    Answer::Ended { now: Some(now.to_owned()) }
}

fn runs(name: &str) -> Answer {
    Answer::RunsAnother { path: Some(format!("/opt/acme/bin/{name}")) }
}

/// That nobody was touched, not even held.
fn assert_untouched(computer: &Computer) {
    for call in ["pin", "send", "send by handle", "send to a group", "set a priority", "quit"] {
        assert_eq!(computer.asked(call), 0, "{call}");
    }
    assert!(computer.done().is_empty());
}

fn answers(sent: Vec<(Aim, Answer)>) -> Vec<Answer> {
    sent.into_iter().map(|(_, answer)| answer).collect()
}

#[test]
fn a_signal_goes_by_the_handle_once() {
    let computer = computer();
    assert_eq!(signals(&computer).send(Signal::Terminate, &aim(400, "server")), SENT);
    assert_eq!(computer.done(), [Done::Sent(400, Signal::Terminate)]);
    assert_eq!(computer.asked("send"), 0);
}

#[test]
fn some_are_refused_before_anything_is_read() {
    let computer = computer();
    let signals = signals(&computer);
    for pid in [0, 1, u32::MAX, i32::MAX.cast_unsigned() + 1] {
        let answer = signals.send(Signal::Terminate, &Aim::new(Id::new(pid, 1), None));
        assert!(matches!(answer, Answer::Refused(Refusal::System) | ENDED), "{pid}: {answer:?}");
    }
    computer.asked("process");
    for pid in [APP, std::process::id()] {
        let answer = signals.send(Signal::Kill, &Aim::new(Id::new(pid, 1), None));
        assert_eq!(answer, Answer::Refused(Refusal::Overterm));
    }
    assert_eq!(computer.asked("process"), 0);
    assert_untouched(&computer);
}

/// The system goes by the real user, and would let this one signal a setuid
/// program that they started, or one that only runs as them for now.
#[test]
fn whoever_isnt_this_users_alone_is_refused() {
    let computer = computer();
    let users = |effective, real, saved| Users {
        effective: User(effective),
        real: User(real),
        saved: User(saved),
    };
    let someone = [
        users(0, 501, 0),
        users(0, 0, 0),
        users(502, 502, 502),
        users(501, 501, 0),
        users(501, 0, 0),
        users(501, 0, 501),
    ];
    for (pid, users) in (600..).zip(someone) {
        let mut program = Program::new(pid, 300, "top");
        program.process.users = users;
        let aim = add(&computer, program);
        for refuses in [false, true] {
            computer.refuse_handles(refuses);
            for signal in Signal::ALL {
                let answer = signals(&computer).send(signal, &aim);
                assert_eq!(answer, Answer::Refused(Refusal::NotYours), "{users:?}");
            }
        }
    }
    assert_untouched(&computer);
}

#[test]
fn one_that_ended_gets_nothing_and_who_has_its_number_is_told() {
    let computer = computer();
    let gone = aim(700, "gone");
    let mut zombie = Program::new(701, 300, "zombie");
    zombie.process.status = crate::process::Status::Zombie;
    let zombie = add(&computer, zombie);
    let before = add(&computer, Program::new(702, 300, "worker"));
    computer.add(stranger(702, "stranger"));
    let signals = signals(&computer);
    assert_eq!(signals.send(Signal::Terminate, &gone), ENDED);
    assert_eq!(signals.send(Signal::Terminate, &zombie), ENDED);
    assert_eq!(signals.send(Signal::Terminate, &before), ended("stranger"));
    assert_untouched(&computer);
}

/// Whenever its number becomes another's, nothing reaches that one.
#[test]
fn a_number_that_is_anothers_by_now_gets_nothing() {
    for (pid, call) in (710..).zip(["pin", "path by handle", "send by handle"]) {
        let computer = computer();
        let aim = add(&computer, Program::new(pid, 300, "worker"));
        computer.before(call, move |computer| {
            computer.add(stranger(pid, "stranger"));
        });
        let answer = signals(&computer).send(Signal::Kill, &aim);
        assert_eq!(answer, ended("stranger"), "before {call}");
        assert!(computer.done().is_empty());
    }
}

#[test]
fn one_that_runs_another_program_by_now_gets_nothing() {
    let computer = computer();
    let signals = signals(&computer);
    let launcher = add(&computer, Program::new(720, 300, "launcher"));
    computer.replace(720, "server");
    assert_eq!(signals.send(Signal::Terminate, &launcher), runs("server"));
    // Between the look and the signal: the handle reaches nobody.
    let launcher = add(&computer, Program::new(721, 300, "launcher"));
    computer.before("send by handle", |computer| computer.replace(721, "server"));
    assert_eq!(signals.send(Signal::Terminate, &launcher), runs("server"));
    // The same file anew is another program still, not an end.
    let shim = add(&computer, Program::new(722, 300, "shim"));
    computer.before("send by handle", |computer| computer.replace(722, "shim"));
    assert_eq!(signals.send(Signal::Terminate, &shim), runs("shim"));
    // It became one that runs as root.
    let sudo = add(&computer, Program::new(723, 300, "tool"));
    computer.before("send by handle", |computer| {
        computer.replace(723, "sudo");
        computer.update(723, |program| *program = setuid(program.clone()));
    });
    assert_eq!(signals.send(Signal::Terminate, &sudo), runs("sudo"));
    let worker = add(&computer, Program::new(724, 300, "worker"));
    computer.before("send by handle", |computer| computer.remove(724));
    assert_eq!(signals.send(Signal::Terminate, &worker), ENDED);
    assert!(computer.done().is_empty());
}

/// Its file was deleted or replaced while it runs, as every update does.
#[test]
fn one_without_a_file_goes_by_its_number_and_start() {
    let computer = computer();
    let mut program = Program::new(740, 300, "server");
    program.path = None;
    let id = computer.add(program);
    let signals = signals(&computer);
    assert_eq!(signals.send(Signal::Terminate, &Aim::new(id, None)), SENT);
    assert_eq!(signals.send(Signal::Terminate, &aim(740, "server")), SENT);
    assert_eq!(computer.done().len(), 2);
}

#[test]
fn one_that_is_stopped_goes_on_so_that_it_can_end() {
    let computer = computer();
    let signals = signals(&computer);
    let send = |signal, change: fn(&mut Program)| {
        let mut program = Program::new(750, 300, "server").stopped();
        change(&mut program);
        assert_eq!(signals.send(signal, &add(&computer, program)), SENT);
        computer.done()
    };
    let sent = |signal| Done::Sent(750, signal);
    for signal in [Signal::Terminate, Signal::Interrupt] {
        assert_eq!(send(signal, |_| {}), [sent(signal), sent(Signal::Continue)]);
    }
    let traced = send(Signal::Terminate, |program| program.process.traced = true);
    assert_eq!(traced, [sent(Signal::Terminate)]);
    for signal in [Signal::Kill, Signal::Stop, Signal::HangUp] {
        assert_eq!(send(signal, |_| {}), [sent(signal)]);
    }
}

#[test]
fn without_a_handle_only_a_single_stop_or_interrupt_goes() {
    let computer = computer();
    computer.refuse_handles(true);
    let signals = signals(&computer);
    let server = aim(400, "server");
    for signal in Signal::ALL {
        let goes = matches!(signal, Signal::Terminate | Signal::Interrupt);
        let expected = if goes { BY_NUMBER } else { Answer::Refused(Refusal::Unpinned) };
        assert_eq!(signals.send(signal, &server), expected, "{signal:?}");
        // As one of several, never.
        let several = answers(signals.send_to_each(signal, std::slice::from_ref(&server)));
        assert_eq!(several, [Answer::Refused(Refusal::Unpinned)]);
    }
    let by_number = |pid, signal| Done::SentByNumber(pid, signal);
    let both = [by_number(400, Signal::Interrupt), by_number(400, Signal::Terminate)];
    assert_eq!(computer.done(), both);

    let launcher = add(&computer, Program::new(760, 300, "launcher"));
    computer.replace(760, "server");
    assert_eq!(signals.send(Signal::Terminate, &launcher), runs("server"));
    let stopped = add(&computer, Program::new(761, 300, "server").stopped());
    assert_eq!(signals.send(Signal::Terminate, &stopped), BY_NUMBER);
    let goes_on = [by_number(761, Signal::Terminate), by_number(761, Signal::Continue)];
    assert_eq!(computer.done(), goes_on);
}

/// The last look is at the start: one that runs the same file and got the
/// number meanwhile isn't it.
#[test]
fn without_a_handle_the_start_is_read_last() {
    let computer = computer();
    computer.refuse_handles(true);
    let worker = add(&computer, Program::new(770, 300, "worker"));
    computer.before("identity", |computer| {
        computer.add(stranger(770, "worker"));
    });
    assert_eq!(signals(&computer).send(Signal::Terminate, &worker), ended("worker"));
    assert!(computer.done().is_empty());
}

#[test]
fn a_tree_goes_parents_first_and_continues_children_first() {
    let computer = computer();
    let signals = signals(&computer);
    let tree = [(800, 300, "supervisor"), (801, 800, "worker"), (802, 801, "leaf")]
        .map(|(pid, parent, name)| add(&computer, Program::new(pid, parent, name)));
    let sent = |signal, pids: [u32; 3]| pids.map(|pid| Done::Sent(pid, signal));
    assert_eq!(answers(signals.send_to_each(Signal::Terminate, &tree)), [SENT, SENT, SENT]);
    assert_eq!(computer.done(), sent(Signal::Terminate, [800, 801, 802]));
    let went_on = signals.send_to_each(Signal::Continue, &tree);
    assert_eq!(went_on.iter().map(|(aim, _)| aim.id.pid).collect::<Vec<_>>(), [802, 801, 800]);
    assert_eq!(computer.done(), sent(Signal::Continue, [802, 801, 800]));
    // One that isn't what was shown: the others are sent to still.
    computer.replace(801, "other");
    let answers = answers(signals.send_to_each(Signal::Terminate, &tree));
    assert_eq!(answers, [SENT, runs("other"), SENT]);
}

/// A shell that ends leaves its children to the system, where they are no
/// pane's any more.
#[test]
fn a_tree_is_looked_at_before_the_first_of_it_ends() {
    let computer = computer();
    computer.end_when_asked(true);
    let tree = [(830, 300, "sh"), (831, 830, "sleep"), (832, 830, "sleep")]
        .map(|(pid, parent, name)| add(&computer, Program::new(pid, parent, name)));
    let signals = isolated(&computer);
    assert_eq!(answers(signals.send_to_each(Signal::Terminate, &tree)), [SENT, SENT, SENT]);
    let other = add(&computer, Program::new(840, 1, "stranger"));
    let answers = answers(signals.send_to_each(Signal::Terminate, &[other]));
    assert_eq!(answers, [Answer::Refused(Refusal::Isolated)]);
}

#[test]
fn a_tree_is_suspended_only_once_its_root_is() {
    let computer = computer();
    let signals = signals(&computer);
    let root = add(&computer, Program::new(700, 1, "runner"));
    let child = add(&computer, Program::new(701, 700, "worker"));
    let both = [root.clone(), child];
    computer.remove(700);
    assert_eq!(signals.suspend(&both), [(root.clone(), ENDED)]);
    assert!(computer.done().is_empty());
    computer.add(Program::new(700, 1, "runner"));
    assert_eq!(answers(signals.suspend(&both)), [SENT, SENT]);
    let sent = [700, 701].map(|pid| Done::Sent(pid, Signal::Stop));
    assert_eq!(computer.done(), sent);
    assert!(computer.process(701).unwrap().is_stopped());
    assert!(signals.suspend(&[]).is_empty());
}

#[test]
fn what_overterm_started_to_work_with_is_refused() {
    let computer = computer();
    let signals = signals(&computer);
    let helper = Answer::Refused(Refusal::Helper);
    assert_eq!(signals.send(Signal::Terminate, &aim(210, "kubectl")), helper);
    assert_eq!(signals.send(Signal::Terminate, &aim(220, "plugin")), helper);
    // A login that is no pane's.
    computer.add(Program::new(230, APP, "login"));
    let below = add(&computer, Program::new(231, 230, "tool"));
    assert_eq!(signals.send(Signal::Terminate, &below), helper);
    assert_untouched(&computer);
    assert_eq!(signals.send(Signal::Terminate, &aim(500, "daemon")), SENT);
    // It says that Overterm's helper started it, and is older than that one:
    // the number was another's then.
    let mut older = Program::new(801, 210, "orphan");
    older.process.id.start = 100_000;
    assert_eq!(signals.send(Signal::Terminate, &add(&computer, older)), SENT);
}

/// Wherever it is by now: one found again after Overterm was started anew, a
/// plugin left behind by the kubectl that started it.
#[test]
fn whoever_is_in_a_helpers_group_is_a_helper() {
    let computer = computer();
    computer.add(Program::new(610, 1, "bash"));
    computer.add(Program::new(611, 610, "terraform").group(610));
    computer.add(Program::new(620, 1, "plugin").group(210));
    let with = with_groups(&computer, [610, 210]);
    for (pid, name) in [(610, "bash"), (611, "terraform"), (620, "plugin")] {
        let answer = with.send(Signal::Terminate, &aim(pid, name));
        assert_eq!(answer, Answer::Refused(Refusal::Helper));
    }
    assert_untouched(&computer);
    assert_eq!(with.send(Signal::Terminate, &aim(500, "daemon")), SENT);
    assert_eq!(signals(&computer).send(Signal::Terminate, &aim(620, "plugin")), SENT);
}

#[test]
fn a_tests_overterm_reaches_only_what_it_started() {
    let computer = computer();
    let signals = isolated(&computer);
    let (daemon, helper) = (aim(500, "daemon"), aim(210, "kubectl"));
    let isolated = Answer::Refused(Refusal::Isolated);
    assert_eq!(signals.send(Signal::Terminate, &daemon), isolated);
    assert_eq!(signals.send(Signal::Continue, &daemon), isolated);
    assert_eq!(signals.set_priority(Priority::Background, &daemon), isolated);
    assert_eq!(signals.quit(&daemon, true), isolated);
    assert_untouched(&computer);
    assert_eq!(signals.send(Signal::Terminate, &aim(400, "server")), SENT);
    assert_eq!(signals.send(Signal::Terminate, &helper), Answer::Refused(Refusal::Helper));
    assert!(signals.own(daemon.id) && signals.own(helper.id));
    assert_eq!(signals.send(Signal::Terminate, &daemon), SENT);
    assert_eq!(signals.send(Signal::Terminate, &helper), SENT);
    signals.disown(daemon.id);
    assert_eq!(signals.send(Signal::Terminate, &daemon), isolated);
    // The number alone owns nobody.
    signals.own(daemon.id);
    let later = add(&computer, stranger(500, "daemon"));
    assert_eq!(signals.send(Signal::Terminate, &later), isolated);

    let persons = super::Signals::made(&computer, APP, started, false);
    assert!(!persons.own(aim(220, "plugin").id));
    let answer = persons.send(Signal::Terminate, &aim(220, "plugin"));
    assert_eq!(answer, Answer::Refused(Refusal::Helper));
}

/// A program of a pane that leads its group (600), with a child in it (601).
fn group() -> (Computer, Aim) {
    let computer = computer();
    let add = |mut program: Program| {
        program.session = Some(200);
        add(&computer, program)
    };
    let leader = add(Program::new(600, 300, "job"));
    add(Program::new(601, 600, "worker").group(600));
    (computer, leader)
}

fn shown<const N: usize>(pids: [u32; N]) -> HashSet<Id> {
    pids.map(|pid| Id::new(pid, u64::from(pid) * 1_000)).into()
}

#[test]
fn a_group_gets_it_once_when_every_member_is_its_own() {
    let (computer, leader) = group();
    let signals = signals(&computer);
    let send = || signals.send_to_group(Signal::Terminate, &leader, &shown([601]));
    assert_eq!(send(), SENT);
    let sent = [Done::SentToGroup(600, Signal::Terminate)];
    assert_eq!(computer.done(), sent);
    let refused = Answer::Refused(Refusal::Group);
    let with = |change: fn(&mut Program)| {
        let mut other = Program::new(602, 600, "other").group(600);
        change(&mut other);
        computer.add(other);
        let answers = [send(), signals.interrupt_group(&leader)];
        computer.remove(602);
        assert_eq!(answers, [refused.clone(), refused.clone()]);
    };
    // The number was another group's before.
    with(|other| other.process.id.start = 1);
    with(|other| other.session = Some(999));
    with(|other| *other = setuid(other.clone()));
    assert!(computer.done().is_empty());
    let helpers = with_groups(&computer, [600]).interrupt_group(&leader);
    assert_eq!(helpers, Answer::Refused(Refusal::Helper));
    assert_eq!(send(), SENT);
}

#[test]
fn a_group_reaches_nobody_that_the_person_wasnt_shown() {
    let (computer, leader) = group();
    let signals = signals(&computer);
    let send = || signals.send_to_group(Signal::Terminate, &leader, &shown([601]));
    computer.add(Program::new(620, 600, "stage").group(600));
    assert_eq!(send(), Answer::Refused(Refusal::GroupChanged));
    assert_eq!(signals.interrupt_group(&leader), SENT);
    computer.done();
    computer.remove(620);
    computer.remove(601);
    assert_eq!(send(), SENT);
    assert_eq!(computer.done(), [Done::SentToGroup(600, Signal::Terminate)]);
}

/// One may have become such a one since the person was asked.
#[test]
fn a_group_with_one_that_is_to_be_left_alone_gets_nothing() {
    let (computer, leader) = group();
    let signals = signals(&computer);
    let with = |parent, name: &str, words: Option<&str>| {
        let mut one = Program::new(610, parent, name).group(600);
        one = words.map(|words| one.clone().words(words)).unwrap_or(one);
        one.words = one.words.filter(|_| words.is_some());
        computer.add(one);
        let answer = signals.send_to_group(Signal::Terminate, &leader, &shown([601, 610]));
        computer.remove(610);
        answer
    };
    let holds = Answer::Refused(Refusal::GroupHolds);
    assert_eq!(with(600, "claude", Some("claude")), holds);
    assert_eq!(with(600, "agent", Some("claude --continue")), holds);
    assert_eq!(with(600, "terraform", Some("terraform apply -auto-approve")), holds);
    assert_eq!(with(600, "terraform", None), holds);
    // The pane's own shell, not a script's.
    assert_eq!(with(200, "zsh", Some("-zsh")), holds);
    assert!(computer.done().is_empty());
    assert_eq!(with(600, "terraform", Some("terraform plan")), SENT);
    assert_eq!(with(600, "sh", Some("sh -c build")), SENT);
}

#[test]
fn a_group_needs_its_leader() {
    let computer = computer();
    let signals = signals(&computer);
    let member = add(&computer, Program::new(600, 300, "job").group(300));
    assert_eq!(signals.interrupt_group(&member), Answer::Refused(Refusal::Group));
    let leader = add(&computer, Program::new(700, 300, "ended"));
    computer.add(stranger(700, "stranger"));
    assert_eq!(signals.interrupt_group(&leader), ended("stranger"));
    // In Overterm's own group.
    let app = computer.process(APP).unwrap().group;
    let answer = signals.interrupt_group(&Aim::new(Id::new(app, 1), None));
    assert_eq!(answer, Answer::Refused(Refusal::Overterm));
    computer.refuse_handles(true);
    let job = add(&computer, Program::new(701, 300, "job"));
    assert_eq!(signals.interrupt_group(&job), Answer::Refused(Refusal::Unpinned));
    assert!(computer.done().is_empty());
}

#[test]
fn a_tests_overterm_reaches_only_a_group_of_its_own() {
    let computer = computer();
    let signals = isolated(&computer);
    let elsewhere = add(&computer, Program::new(800, 1, "job"));
    assert_eq!(signals.interrupt_group(&elsewhere), Answer::Refused(Refusal::Isolated));
    let job = add(&computer, Program::new(600, 300, "job"));
    computer.add(Program::new(801, 1, "member").group(600));
    assert_eq!(signals.interrupt_group(&job), Answer::Refused(Refusal::Group));
    assert!(computer.done().is_empty());
}

fn app(computer: &Computer, program: Program) -> Aim {
    computer.set_app(program.id().pid, program.path.as_deref().unwrap_or_default());
    add(computer, program)
}

#[test]
fn an_app_is_asked_to_quit() {
    let computer = computer();
    let signals = signals(&computer);
    let acme = app(&computer, Program::new(700, 1, "Acme"));
    assert_eq!(signals.quit(&acme, false), SENT);
    assert_eq!(computer.asked("pin"), 1);
    assert_eq!(signals.quit(&acme, true), SENT);
    assert_eq!(computer.done(), [Done::AskedToQuit(700, false), Done::AskedToQuit(700, true)]);
    assert_eq!(signals.quit(&acme, false), ENDED);
    // It can only answer once it goes on.
    let stopped = app(&computer, Program::new(750, 1, "Acme").stopped());
    assert_eq!(signals.quit(&stopped, false), SENT);
    let goes_on = [Done::AskedToQuit(750, false), Done::Sent(750, Signal::Continue)];
    assert_eq!(computer.done(), goes_on);
    let forced = app(&computer, Program::new(751, 1, "Acme").stopped());
    assert_eq!(signals.quit(&forced, true), SENT);
    assert_eq!(computer.done(), [Done::AskedToQuit(751, true)]);
}

#[test]
fn a_quit_is_refused_as_a_signal_is() {
    let computer = computer();
    let signals = signals(&computer);
    let sudo = app(&computer, setuid(Program::new(710, 1, "AcmeRoot")));
    for force in [false, true] {
        let quit = |aim: &Aim| signals.quit(aim, force);
        assert_eq!(quit(&aim(1, "launchd")), Answer::Refused(Refusal::System));
        assert_eq!(quit(&aim(APP, "Overterm")), Answer::Refused(Refusal::Overterm));
        assert_eq!(quit(&aim(220, "plugin")), Answer::Refused(Refusal::Helper));
        assert_eq!(quit(&sudo), Answer::Refused(Refusal::NotYours));
    }
    assert_untouched(&computer);
}

#[test]
fn what_cant_be_asked_to_quit_gets_a_signal() {
    let computer = computer();
    let signals = signals(&computer);
    let tool = add(&computer, Program::new(720, 1, "tool").stopped());
    assert_eq!(signals.quit(&tool, false), SENT);
    let terminate = [Signal::Terminate, Signal::Continue].map(|signal| Done::Sent(720, signal));
    assert_eq!(computer.done(), terminate);
    assert_eq!(signals.quit(&tool, true), SENT);
    assert_eq!(computer.done(), [Done::Sent(720, Signal::Kill)]);
    // Its bundle's program became a runtime: another file is asked for.
    let java = add(&computer, Program::new(740, 1, "java"));
    computer.set_app(740, "/Applications/Acme.app/Contents/MacOS/Acme");
    assert_eq!(signals.quit(&java, false), SENT);
    // Nor is one whose file can't be told.
    let mut unread = Program::new(760, 1, "Acme");
    unread.path = None;
    let unread = add(&computer, unread);
    computer.asked("quit");
    assert_eq!(signals.quit(&unread, false), SENT);
    assert_eq!(computer.asked("quit"), 0);
    let sent = [740, 760].map(|pid| Done::Sent(pid, Signal::Terminate));
    assert_eq!(computer.done(), sent);
}

#[test]
fn a_quit_asks_only_the_app_that_was_shown() {
    let computer = computer();
    let signals = signals(&computer);
    let ended_since = app(&computer, Program::new(730, 1, "Acme"));
    computer.add(stranger(730, "Globex"));
    assert_eq!(signals.quit(&ended_since, false), ended("Globex"));
    let updated = app(&computer, Program::new(731, 1, "Acme"));
    computer.replace(731, "updater");
    assert_eq!(signals.quit(&updated, false), runs("updater"));
    let racing = app(&computer, Program::new(732, 1, "Acme"));
    computer.before("quit", |computer| computer.replace(732, "updater"));
    assert_eq!(signals.quit(&racing, true), runs("updater"));
    assert!(computer.done().is_empty());
    let unpinned = app(&computer, Program::new(733, 1, "Acme"));
    computer.refuse_handles(true);
    assert_eq!(signals.quit(&unpinned, true), Answer::Refused(Refusal::Unpinned));
    assert_eq!(signals.quit(&unpinned, false), BY_NUMBER);
    assert_eq!(computer.done(), [Done::SentByNumber(733, Signal::Terminate)]);
}

#[test]
fn a_priority_is_set_as_carefully_as_a_signal_is_sent() {
    let computer = computer();
    let signals = signals(&computer);
    let server = aim(400, "server");
    for priority in [Priority::Background, Priority::Normal, Priority::Nice(5)] {
        assert_eq!(signals.set_priority(priority, &server), SENT);
        assert_eq!(computer.done(), [Done::Prioritized(400, priority)]);
    }
    for nice in [5, 1] {
        let answer = signals.set_priority(Priority::Nice(nice), &server);
        assert_eq!(answer, Answer::Refused(Refusal::NiceDown));
    }
    let set = |aim: &Aim| signals.set_priority(Priority::Background, aim);
    assert_eq!(set(&aim(1, "launchd")), Answer::Refused(Refusal::System));
    assert_eq!(set(&aim(APP, "Overterm")), Answer::Refused(Refusal::Overterm));
    assert_eq!(set(&aim(220, "plugin")), Answer::Refused(Refusal::Helper));
    assert_eq!(set(&aim(200, "login")), Answer::Refused(Refusal::NotYours));

    let tool = add(&computer, Program::new(410, 300, "tool"));
    computer.replace(410, "other");
    assert_eq!(set(&tool), runs("other"));
    computer.add(stranger(410, "stranger"));
    assert_eq!(set(&tool), ended("stranger"));
    computer.refuse_handles(true);
    assert_eq!(set(&server), Answer::Refused(Refusal::Unpinned));
    assert!(computer.done().is_empty());
}

/// What was started is asked at every sending: a pane may have come since.
#[test]
fn what_overterm_started_is_asked_each_time() {
    let computer = computer();
    static HAS_PANE: AtomicBool = AtomicBool::new(false);
    let started = || if HAS_PANE.load(Ordering::Relaxed) { started() } else { Started::default() };
    let signals = Signals::made(&computer, APP, started, false);
    let server = aim(400, "server");
    let answer = signals.send(Signal::Terminate, &server);
    assert_eq!(answer, Answer::Refused(Refusal::Helper));
    HAS_PANE.store(true, Ordering::Relaxed);
    assert_eq!(signals.send(Signal::Terminate, &server), SENT);
}
