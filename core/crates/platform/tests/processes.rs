//! Processes and ptys, on real programs. What the Swift app's tests of
//! `ManagedProcess`, `Git.run`, `KubeProcessRun` and `TerraformRun` check, by
//! meaning.
#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use overterm_platform::process::warden::Guard;
use overterm_platform::process::{
    Began, Cancel, Command, Environment, Exit, Finished, Keep, Leftovers, Outcome, Pool,
    ProcessError, ProcessId, Processes, PtySize, Ready, Run, Runner, Service, ServiceError,
    ServiceStart, Signal, Stopped, Stream, find_program,
};

const HELPER: &str = env!("CARGO_BIN_EXE_overterm-platform-helper");

fn processes() -> Processes {
    Processes::new(Guard::Nobody).unwrap()
}

fn environment() -> Environment {
    Environment::empty().with("PATH", "/usr/bin:/bin").with("LC_ALL", "C")
}

fn shell(script: &str) -> Command {
    Command::new("/bin/sh", environment()).arg("-c").arg(script)
}

fn run(run: Run) -> Finished {
    processes().run(run, &Cancel::new()).unwrap()
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap().trim_end()
}

#[track_caller]
fn eventually(what: &str, is_it: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !is_it() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The process whose number a program wrote to `file`.
#[track_caller]
fn written(file: &Path) -> ProcessId {
    let read = || fs::read_to_string(file).ok()?.trim().parse().ok().and_then(ProcessId::of);
    eventually(&format!("{file:?} names a process"), || read().is_some());
    read().unwrap()
}

// Runs

#[test]
fn its_output_and_exit_are_told() {
    let done = run(Run::new(shell("printf out; printf err >&2; exit 3")));
    assert_eq!((done.exit, done.stopped), (Exit::Code(3), None));
    assert_eq!((text(&done.stdout), text(&done.stderr)), ("out", "err"));
    assert!(!done.stdout_cut && !done.stderr_cut);
    let done = run(Run::new(shell("kill -SEGV $$")));
    assert_eq!(done.exit, Exit::Signal(libc::SIGSEGV), "a crash is no exit code");
}

/// macOS answers for a suspended child as it does for one that has ended.
#[test]
fn one_that_is_suspended_has_not_ended() {
    let processes = processes();
    let child = processes.spawn(shell("sleep 0.2; exit 3")).unwrap();
    child.signal(Signal::Suspend).unwrap();
    assert_eq!(child.wait_for(Duration::from_millis(500)), None);
    assert!(child.is_running());
    child.signal(Signal::Continue).unwrap();
    assert_eq!(child.wait_for(Duration::from_secs(10)), Some(Exit::Code(3)));
}

#[test]
fn what_cannot_start_is_told_apart() {
    let folder = tempfile::tempdir().unwrap();
    let start = |command| processes().run(Run::new(command), &Cancel::new()).unwrap_err();
    let missing = start(Command::new("/nonexistent/program", environment()));
    assert!(matches!(missing, ProcessError::Start { .. }), "{missing:?}");
    let nowhere = start(shell("true").directory("/nonexistent"));
    assert!(matches!(nowhere, ProcessError::NoFolder { .. }), "{nowhere:?}");
    let file = folder.path().join("plain");
    fs::write(&file, "").unwrap();
    assert!(matches!(start(Command::new(&file, environment())), ProcessError::Start { .. }));
    assert!(matches!(start(Command::new("sh", environment())), ProcessError::Refused(_)));
}

#[test]
fn it_has_the_environment_and_folder_it_is_given_and_no_other() {
    let folder = tempfile::tempdir().unwrap();
    let command = Command::new("/usr/bin/env", Environment::empty().with("ONLY", "this"))
        .directory(folder.path());
    assert_eq!(text(&run(Run::new(command)).stdout), "ONLY=this");
    let done = run(Run::new(shell("pwd -P").directory(folder.path())));
    assert_eq!(Path::new(text(&done.stdout)), folder.path().canonicalize().unwrap());
}

#[test]
fn input_is_written_and_a_program_that_reads_none_is_no_trouble() {
    let input = vec![b'x'; 1 << 20];
    let done = run(Run::new(shell("cat")).input(input.clone()));
    assert_eq!(done.stdout, input, "both ways at once, more than a pipe holds");
    let done = run(Run::new(shell("exit 0")).input(input));
    assert_eq!(done.exit, Exit::Code(0));
    assert_eq!(
        text(&run(Run::new(shell("cat; echo end"))).stdout),
        "end",
        "without input there is none"
    );
}

#[test]
fn a_hung_tool_ends_at_its_time() {
    let started = Instant::now();
    let done = run(Run::new(shell("trap '' TERM; echo began; while :; do sleep 0.1; done"))
        .timeout(Some(Duration::from_millis(300)))
        .stopped_by(Signal::Terminate, Duration::from_millis(200)));
    assert_eq!(done.stopped, Some(Stopped::TimedOut));
    assert_eq!(done.exit, Exit::Signal(libc::SIGKILL));
    assert_eq!(text(&done.stdout), "began", "what came is kept");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn much_of_both_streams_blocks_nothing() {
    let done = run(Run::new(shell(
        "i=0; while [ $i -lt 4000 ]; do echo 0123456789012345678901234567890123456789; \
         echo 0123456789012345678901234567890123456789 >&2; i=$((i+1)); done",
    ))
    .keep_stderr(Keep::Last(100)));
    assert_eq!(done.stdout.len(), 4000 * 41);
    assert_eq!(done.stderr.len(), 100);
    assert!(done.stderr_cut && !done.stdout_cut);
}

#[test]
fn a_limit_stops_the_tool_and_keeps_what_came() {
    // Inside a line: at the end of one there may be nothing more to cut.
    let done =
        run(Run::new(shell("while :; do echo line; done")).keep_stdout(Keep::FirstThenStop(1001)));
    assert_eq!(done.stopped, Some(Stopped::HadEnough));
    assert_eq!(done.stdout.len(), 1001);
    assert!(done.stdout_cut);
}

#[test]
fn output_is_heard_as_it_comes() {
    let folder = tempfile::tempdir().unwrap();
    let go = folder.path().join("go");
    let heard: Arc<Mutex<Vec<u8>>> = Arc::default();
    let hears = heard.clone();
    let go_when_heard = go.clone();
    // It goes on only once its first line was heard.
    let script = format!(
        "echo first >&2; while [ ! -e '{}' ]; do sleep 0.02; done; echo second >&2",
        go.display()
    );
    let done = run(Run::new(shell(&script)).on_stderr(move |bytes| {
        hears.lock().unwrap().extend(bytes);
        fs::write(&go_when_heard, "").unwrap();
    }));
    assert_eq!(done.exit, Exit::Code(0));
    assert_eq!(text(&heard.lock().unwrap()), "first\nsecond");
}

#[test]
fn a_cancel_stops_it_and_one_before_the_start_lets_nothing_start() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("ran");
    let cancel = Cancel::new();
    let (cancels, seen) = (cancel.clone(), file.clone());
    std::thread::spawn(move || {
        eventually("started", || seen.exists());
        cancels.cancel();
    });
    let command = shell("trap 'echo asked; exit 4' INT; : > ran; while :; do sleep 0.05; done")
        .directory(folder.path());
    let stopped = Run::new(command).stopped_by(Signal::Interrupt, Duration::from_secs(5));
    let done = processes().run(stopped, &cancel).unwrap();
    assert_eq!((done.stopped, done.exit), (Some(Stopped::Cancelled), Exit::Code(4)));
    assert_eq!(text(&done.stdout), "asked");

    fs::remove_file(&file).unwrap();
    let again = processes().run(Run::new(shell(": > ran").directory(folder.path())), &cancel);
    assert!(matches!(again, Err(ProcessError::Cancelled)));
    assert!(!file.exists());
}

/// One that writes, or holds a lock, is never left half done.
#[test]
fn an_uncancellable_run_goes_to_its_end() {
    let cancel = Cancel::new();
    let cancels = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        cancels.cancel();
    });
    let done =
        processes().run(Run::new(shell("sleep 0.4; echo whole")).uncancellable(), &cancel).unwrap();
    assert_eq!((done.stopped, text(&done.stdout)), (None, "whole"));
}

#[test]
fn what_it_leaves_behind_is_swept_or_left_as_asked() {
    let folder = tempfile::tempdir().unwrap();
    let left = |name: &str| {
        shell(&format!("sleep 1000 >/dev/null 2>&1 & echo $! > {name}")).directory(folder.path())
    };
    run(Run::new(left("swept")));
    let swept: u32 =
        fs::read_to_string(folder.path().join("swept")).unwrap().trim().parse().unwrap();
    eventually("swept", || ProcessId::of(swept).is_none());
    run(Run::new(left("left")).leftovers(Leftovers::Leave));
    let left = written(&folder.path().join("left"));
    assert!(left.is_running());
    end(left);
}

fn end(id: ProcessId) {
    use rustix::process::{Pid, Signal, kill_process};
    kill_process(Pid::from_raw(id.pid().cast_signed()).unwrap(), Signal::KILL).unwrap();
}

/// `git fetch` left ssh holding its pipe, and the call hung.
#[test]
fn a_child_that_holds_the_pipe_does_not_hang_the_run() {
    let folder = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let command = shell("echo out; sleep 1000 & echo $! > pid").directory(folder.path());
    let done = run(Run::new(command).leftovers(Leftovers::Leave));
    assert_eq!((done.exit, text(&done.stdout)), (Exit::Code(0), "out"));
    assert!(started.elapsed() < Duration::from_secs(5));
    end(written(&folder.path().join("pid")));
}

#[test]
fn a_listener_that_panics_leaves_nothing_running() {
    let folder = tempfile::tempdir().unwrap();
    let command = shell("echo $$ > pid; echo word; exec sleep 1000").directory(folder.path());
    let panicked =
        std::panic::catch_unwind(|| run(Run::new(command).on_stdout(|_| panic!("on purpose"))));
    assert!(panicked.is_err());
    let pid: u32 = fs::read_to_string(folder.path().join("pid")).unwrap().trim().parse().unwrap();
    eventually("gone", || ProcessId::of(pid).is_none());
}

// What a child is given

#[test]
fn no_descriptor_leaks_and_the_chosen_ones_arrive() {
    let folder = tempfile::tempdir().unwrap();
    // Open here without close-on-exec, as a library may leave one.
    let leak = fs::File::open("/dev/null").unwrap();
    rustix::io::fcntl_setfd(&leak, rustix::io::FdFlags::empty()).unwrap();
    let helper = || Command::new(HELPER, environment()).arg("descriptors");
    assert_eq!(text(&run(Run::new(helper())).stdout), "0 1 2");

    let file = folder.path().join("plan");
    fs::write(&file, "the plan").unwrap();
    let open = || fs::File::open(&file).unwrap();
    let done = run(Run::new(helper().descriptor(3, open()).descriptor(9, open())));
    assert_eq!(text(&done.stdout), "0 1 2 3 9");
    let done = run(Run::new(shell("cat /dev/fd/3").descriptor(3, open())));
    assert_eq!(text(&done.stdout), "the plan");
    for number in [2, 256] {
        let refused =
            processes().run(Run::new(helper().descriptor(number, open())), &Cancel::new());
        assert!(matches!(refused, Err(ProcessError::Refused(_))));
    }
    // Held ones are forked on every system.
    let (mut reader, writer) = std::io::pipe().unwrap();
    let out = fs::File::from(std::os::fd::OwnedFd::from(writer));
    let held = processes()
        .hold_detached(helper().descriptor(5, open()).stdout(Stream::File(out)))
        .unwrap();
    let detached = held.release().unwrap();
    let mut said = String::new();
    reader.read_to_string(&mut said).unwrap();
    assert_eq!(said.trim(), "0 1 2 5");
    assert_eq!(detached.wait(), Exit::Code(0));
}

#[test]
fn signals_are_as_new_whatever_the_app_ignores() {
    let helper = || Command::new(HELPER, environment()).arg("signals");
    // The test harness itself may be started with some ignored (nohup).
    assert_eq!(text(&run(Run::new(helper())).stdout), "");
    let processes = processes();
    let (mut reader, writer) = std::io::pipe().unwrap();
    let out = fs::File::from(std::os::fd::OwnedFd::from(writer));
    let detached =
        processes.hold_detached(helper().stdout(Stream::File(out))).unwrap().release().unwrap();
    let mut said = String::new();
    reader.read_to_string(&mut said).unwrap();
    assert_eq!(said, "");
    detached.wait();
}

// Children

#[test]
fn a_child_is_talked_to_while_it_runs() {
    let processes = processes();
    let mut child = processes
        .spawn(
            shell("while read line; do echo \"got $line\"; done")
                .stdin(Stream::Piped)
                .stdout(Stream::Piped)
                .purpose("an echo"),
        )
        .unwrap();
    // One that nothing was said of isn't named.
    let other = processes.spawn(shell("exit 0")).unwrap();
    assert_eq!(processes.purposes(), [(child.id(), "an echo".to_owned())]);
    other.wait();
    let (mut stdin, stdout) = (child.take_stdin().unwrap(), child.take_stdout().unwrap());
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(stdout));
    for word in ["one", "two"] {
        writeln!(stdin, "{word}").unwrap();
        assert_eq!(lines.next().unwrap().unwrap(), format!("got {word}"));
    }
    assert!(child.is_running());
    assert_eq!(processes.running(), [child.id()]);
    drop(stdin);
    assert_eq!(child.wait(), Exit::Code(0));
    assert!(lines.next().is_none());
    assert_eq!(processes.purposes(), []);
}

/// An exec plugin a proxy started: its parent gone, no walk finds it; one
/// that left the group, only a walk does.
#[test]
fn what_it_started_ends_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let processes = processes();
    let child = processes
        .spawn(
            shell(
                "sh -c 'sleep 1000 & echo $! > orphan'; \
                 sh -c 'trap \"\" TERM; echo $$ > stubborn; while :; do sleep 0.1; done' & \
                 perl -MPOSIX -e 'POSIX::setsid(); open F, \">\", \"stray\"; print F $$; close F; sleep 1000' & \
                 wait",
            )
            .directory(folder.path()),
        )
        .unwrap();
    let started: Vec<ProcessId> = ["orphan", "stubborn", "stray"]
        .iter()
        .map(|name| written(&folder.path().join(name)))
        .collect();
    let id = child.id();
    child.close_within(Duration::from_millis(300));
    for one in started.iter().chain([&id]) {
        eventually(&format!("{one} ends"), || !one.is_running());
    }
    eventually("collected", || processes.running().is_empty());
}

#[test]
fn quitting_ends_everything_and_lets_nothing_start() {
    let folder = tempfile::tempdir().unwrap();
    let processes = processes();
    let child =
        processes.spawn(shell("echo $$ > child; sleep 1000").directory(folder.path())).unwrap();
    written(&folder.path().join("child"));
    let run_on = |script: &str, uncancellable: bool| {
        let (processes, run) =
            (processes.clone(), Run::new(shell(script).directory(folder.path())));
        let run = run.stopped_by(Signal::Interrupt, Duration::from_secs(5));
        let run = if uncancellable { run.uncancellable() } else { run };
        std::thread::spawn(move || processes.run(run, &Cancel::new()).unwrap())
    };
    let read = run_on("trap 'exit 5' INT; echo $$ > read; while :; do sleep 0.05; done", false);
    let write = run_on("trap 'echo cut; exit 5' INT; echo $$ > write; sleep 0.5; echo whole", true);
    written(&folder.path().join("read"));
    written(&folder.path().join("write"));
    processes.shutdown(Duration::from_secs(5));
    assert!(!child.is_running());
    let read = read.join().unwrap();
    assert_eq!((read.exit, read.stopped), (Exit::Code(5), Some(Stopped::Quit)));
    let write = write.join().unwrap();
    assert_eq!((text(&write.stdout), write.stopped), ("whole", None), "a write was waited for");
    assert!(matches!(processes.spawn(shell("true")), Err(ProcessError::Quitting)));
    assert!(matches!(processes.hold_detached(shell("true")), Err(ProcessError::Quitting)));
    assert!(matches!(
        processes.run(Run::new(shell("true")), &Cancel::new()),
        Err(ProcessError::Quitting)
    ));
}

#[test]
fn a_write_past_the_grace_is_interrupted_when_quitting() {
    let folder = tempfile::tempdir().unwrap();
    let processes = processes();
    let runs = processes.clone();
    let command = shell("echo $$ > write; trap 'exit 6' INT; while :; do sleep 0.05; done")
        .directory(folder.path());
    let run =
        Run::new(command).uncancellable().stopped_by(Signal::Interrupt, Duration::from_secs(5));
    let write = std::thread::spawn(move || runs.run(run, &Cancel::new()).unwrap());
    written(&folder.path().join("write"));
    let started = Instant::now();
    processes.shutdown(Duration::from_millis(300));
    let write = write.join().unwrap();
    assert_eq!((write.exit, write.stopped), (Exit::Code(6), Some(Stopped::Quit)));
    assert!(started.elapsed() < Duration::from_secs(3));
}

// Detached

#[test]
fn a_held_one_runs_only_when_let_go_and_is_found_again_by_its_id() {
    let folder = tempfile::tempdir().unwrap();
    let processes = processes();
    let command = || shell("echo $$ > ran; exec sleep 1000").directory(folder.path());
    let held = processes.hold_detached(command()).unwrap();
    let id = held.id();
    assert!(id.is_running());
    drop(held);
    assert!(!id.is_running());
    assert!(!folder.path().join("ran").exists());

    let held = processes.hold_detached(command()).unwrap();
    assert!(held.outlives_the_app() && processes.can_outlive_the_app());
    let kept = held.id().to_string();
    let detached = held.release().unwrap();
    assert_eq!(written(&folder.path().join("ran")), detached.id());
    processes.shutdown(Duration::from_millis(100));
    drop(detached);
    let found: ProcessId = kept.parse().unwrap();
    assert!(found.is_running(), "quitting leaves it");
    assert_eq!(found.session(), [found]);
    eventually("its program", || found.program().is_some_and(|program| program.ends_with("sleep")));
    let next = processes_that_start();
    assert!(next.signal_session(&found, Signal::Terminate).unwrap());
    eventually("ended", || !found.is_running());
    assert!(!next.signal_session(&found, Signal::Terminate).unwrap(), "none is left");
    assert!(!found.kill_session());

    let missing = processes_that_start()
        .hold_detached(Command::new("/nonexistent/x", environment()))
        .unwrap();
    assert!(matches!(missing.release(), Err(ProcessError::Start { .. })));
}

fn processes_that_start() -> Processes {
    processes()
}

// Launched

fn launching() -> Processes {
    Processes::new(Guard::Program(HELPER.into())).unwrap()
}

#[test]
fn a_launched_program_has_all_that_is_its_own_and_its_end_is_written_down() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    fs::write(at("three"), "handed over").unwrap();
    let script = "cat /dev/fd/3; echo $0 $1 $MINE; pwd -P; echo err >&2; exit 3";
    let command = Command::new("/bin/sh", environment().with("MINE", "a variable"))
        .args(["-c", script])
        .args(["zero", "one two"])
        .directory(folder.path())
        .descriptor(3, fs::File::open(at("three")).unwrap())
        .stdout(Stream::File(fs::File::create(at("out")).unwrap()))
        .stderr(Stream::File(fs::File::create(at("err")).unwrap()));
    let processes = launching();
    let held = processes.hold_launched(command, &at("outcome"), "").unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(Outcome::read(&at("outcome")).unwrap(), None);
    let launched = held.release().unwrap();
    assert_eq!(launched.wait(), Exit::Code(3));
    assert_eq!(Outcome::read(&at("outcome")).unwrap(), Some(Outcome::Ended(Exit::Code(3))));
    let real = folder.path().canonicalize().unwrap();
    let expected = format!("handed overzero one two a variable\n{}\n", real.display());
    assert_eq!(fs::read_to_string(at("out")).unwrap(), expected);
    assert_eq!(fs::read_to_string(at("err")).unwrap(), "err\n");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 4, "and nothing else is there");

    let again = processes.hold_launched(shell("true"), &at("outcome"), "");
    assert!(matches!(again, Err(ProcessError::Refused(_))), "it would be taken for this one's");
}

#[test]
fn a_launcher_hears_the_interrupt_and_waits_for_the_program() {
    let folder = tempfile::tempdir().unwrap();
    let outcome = folder.path().join("outcome");
    let script = "trap 'sleep 0.3; exit 7' INT; echo $$ > ran; while :; do sleep 0.02; done";
    let processes = launching();
    let launched = processes
        .hold_launched(shell(script).directory(folder.path()), &outcome, "")
        .unwrap()
        .release()
        .unwrap();
    let program = written(&folder.path().join("ran"));
    assert_ne!(program, launched.id());
    let kept = launched.id().to_string();
    drop((launched, processes));
    let found: ProcessId = kept.parse().unwrap();
    assert!(found.session().contains(&program));
    assert!(launching().signal_session(&found, Signal::Interrupt).unwrap());
    eventually("it ends", || !found.is_running());
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Ended(Exit::Code(7))));
}

#[test]
fn an_interrupt_before_the_start_lets_nothing_start() {
    let folder = tempfile::tempdir().unwrap();
    let outcome = folder.path().join("outcome");
    let processes = launching();
    let command = shell("echo ran > ran").directory(folder.path());
    let held = processes.hold_launched(command, &outcome, "").unwrap();
    // It makes its session first.
    eventually("sent", || processes.signal_session(&held.id(), Signal::Interrupt).unwrap());
    held.release().unwrap().wait();
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Interrupted));
    assert!(!folder.path().join("ran").exists());
}

#[test]
fn what_a_launched_program_leaves_ends_before_its_outcome_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let outcome = folder.path().join("outcome");
    // One of them in a group of its own. They go on until they were seen: what
    // has ended names no process any more.
    let script = "sh -c 'trap \"\" INT TERM; echo $$ > one; while :; do sleep 1; done' &
        perl -e 'setpgrp; open F, \">two\"; print F $$; close F; sleep 1000' &
        n=0; while [ ! -e seen ] && [ $n -lt 1500 ]; do n=$((n+1)); sleep 0.02; done; kill -9 $$";
    let launched = launching()
        .hold_launched(shell(script).directory(folder.path()), &outcome, "")
        .unwrap()
        .release()
        .unwrap();
    let left = ["one", "two"].map(|name| written(&folder.path().join(name)));
    fs::write(folder.path().join("seen"), "").unwrap();
    eventually("an outcome", || outcome.exists());
    assert!(left.iter().all(|one| !one.is_running()));
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Ended(Exit::Signal(9))));
    assert_eq!(launched.wait(), Exit::Code(137));
}

/// Its helpers are nothing without it. What else it leaves is wanted: a tunnel that a
/// provisioner has opened.
#[test]
fn only_a_launched_programs_helpers_end_with_it() {
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let outcome = folder.path().join("outcome");
    let helper = folder.path().join("acme-provider-net_v1");
    // Linux starts no program that is open for writing, which a copy may still be in a
    // child of another test. macOS says of a link whichever name it likes.
    let is_linked = cfg!(target_os = "linux") && fs::hard_link(HELPER, &helper).is_ok();
    if !is_linked {
        fs::copy(HELPER, &helper).unwrap();
    }
    let script = "./acme-provider-net_v1 read-later none never & echo $! > one
        sleep 1000 & echo $! > two; n=0; while [ ! -e seen ] && [ $n -lt 1500 ]; do n=$((n+1)); sleep 0.02; done";
    let command = shell(script).directory(folder.path());
    let launched = launching().hold_launched(command, &outcome, "acme-provider-").unwrap();
    let launched = launched.release().unwrap();
    let [helper, other] = ["one", "two"].map(|name| written(&folder.path().join(name)));
    eventually("it is the helper", || {
        helper.program().is_some_and(|program| program.ends_with("acme-provider-net_v1"))
    });
    fs::write(folder.path().join("seen"), "").unwrap();
    assert_eq!(launched.wait(), Exit::Code(0));
    assert!(!helper.is_running() && other.is_running());
    assert_eq!(Outcome::left(&outcome).unwrap(), [other]);
    assert_eq!(Began::read(&outcome).unwrap(), Began::No, "the outcome says it");
    end(other);
}

/// Its exit code is its own, and what it left may run for days.
#[test]
fn one_of_its_own_name_that_a_program_leaves_is_not_waited_for() {
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let outcome = folder.path().join("outcome");
    let command = Command::new(HELPER, environment()).args(["starts", HELPER, "go"]);
    let command = command.directory(folder.path());
    let launched = launching().hold_launched(command, &outcome, "acme-provider-").unwrap();
    let launched = launched.release().unwrap();
    let other = written(&folder.path().join("started"));
    fs::write(folder.path().join("go"), "").unwrap();
    let exit = launched.wait_for(Duration::from_secs(10));
    let is_there = other.is_running();
    end(other);
    assert_eq!(exit, Some(Exit::Code(0)));
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Ended(Exit::Code(0))));
    assert_eq!(Outcome::left(&outcome).unwrap(), [other]);
    assert!(is_there);
}

/// A script by the same name that starts it and doesn't become it. An interrupt ends the
/// script alone, and its helpers are of use as long as the program is there.
#[test]
fn a_program_behind_a_script_is_waited_for() {
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let at = |name: &str| folder.path().join(name);
    let outcome = at("outcome");
    let copy = |name: &str| {
        fs::create_dir_all(at(name).parent().unwrap()).unwrap();
        fs::copy(HELPER, at(name)).unwrap();
        at(name)
    };
    let (real, provider) = (copy("real/acme"), copy("real/acme-provider"));
    // The provider belongs to the program, which it was started by.
    let script = format!(
        "#!/bin/sh\ncd '{}'; trap 'exit 130' INT\n'{}' starts '{}' go &\necho $! > ran\nwait\n",
        folder.path().display(),
        real.display(),
        provider.display(),
    );
    fs::write(at("acme"), script).unwrap();
    fs::set_permissions(at("acme"), fs::Permissions::from_mode(0o700)).unwrap();
    let command = Command::new(at("acme"), environment());
    let launched = launching().hold_launched(command, &outcome, "acme-provider").unwrap();
    let launched = launched.release().unwrap();
    let program = written(&at("ran"));
    let helper = written(&at("started"));
    launched.signal(Signal::Interrupt).unwrap();
    eventually("the program is the one", || {
        Began::read(&outcome).unwrap() == Began::As(program) || !program.is_running()
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(program.is_running() && helper.is_running() && launched.id().is_running());
    assert_eq!(Outcome::read(&outcome).unwrap(), None);
    fs::write(at("go"), "").unwrap();
    launched.wait();
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Ended(Exit::Unknown)));
    assert!(!program.is_running() && !helper.is_running());
}

#[test]
fn a_launched_program_outlives_its_launcher() {
    let folder = tempfile::tempdir().unwrap();
    let outcome = folder.path().join("outcome");
    let command = shell("echo $$ > ran; exec sleep 1000").directory(folder.path());
    let launched = launching().hold_launched(command, &outcome, "").unwrap().release().unwrap();
    let program = written(&folder.path().join("ran"));
    eventually("it is written down", || Began::read(&outcome).unwrap() == Began::As(program));
    end(launched.id());
    assert_eq!(launched.wait(), Exit::Signal(9));
    assert_eq!(launched.id().session(), [program]);
    assert_eq!(Began::read(&outcome).unwrap(), Began::As(program));
    assert_eq!(Outcome::read(&outcome).unwrap(), None);
    assert!(processes().signal_session(&launched.id(), Signal::Kill).unwrap());
    eventually("it ends", || !program.is_running());
}

#[test]
fn a_launched_program_that_cannot_start_is_told_before_or_in_the_outcome() {
    let folder = tempfile::tempdir().unwrap();
    let outcome = folder.path().join("outcome");
    let processes = launching();
    let launch = |command| processes.hold_launched(command, &outcome, "").map(|_| ());
    let missing = launch(Command::new("/nonexistent/x", environment())).unwrap_err();
    assert!(matches!(missing, ProcessError::Start { .. }));
    let nowhere = launch(shell("true").directory("/nonexistent")).unwrap_err();
    assert!(matches!(nowhere, ProcessError::NoFolder { .. }));
    let relative = processes.hold_launched(shell("true"), Path::new("outcome"), "").map(|_| ());
    assert!(matches!(relative, Err(ProcessError::Refused(_))));
    let nobody = self::processes().hold_launched(shell("true"), &outcome, "").map(|_| ());
    assert!(matches!(nobody, Err(ProcessError::Refused(_))));

    let plain = folder.path().join("plain");
    fs::write(&plain, "").unwrap();
    let command = Command::new(plain, environment());
    processes.hold_launched(command, &outcome, "").unwrap().release().unwrap().wait();
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::NotStarted(libc::EACCES)));
}

// Services

fn service(command: Command, ready: Ready) -> ServiceStart {
    ServiceStart { command, ready, timeout: Duration::from_secs(10), removing: Vec::new() }
}

#[test]
fn a_service_is_ready_by_a_line_or_a_socket() {
    let processes = processes();
    let script = "echo hello; sleep 0.1; echo Starting to serve; exec sleep 1000";
    let line = service(shell(script), Ready::line(|line| line.starts_with("Starting to serve")));
    let line = Service::start(&processes, line, &Cancel::new()).unwrap();
    assert!(line.is_running() && line.stdout().contains("Starting to serve"));

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("s");
    // One left by a process that died: removed before the start.
    drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
    let script = format!(
        "use IO::Socket::UNIX; my $s = IO::Socket::UNIX->new(Type => SOCK_STREAM, Local => '{}', Listen => 5) or die; \
         while (my $c = $s->accept) {{ close $c }}",
        path.display()
    );
    let mut socket = service(
        Command::new("/usr/bin/perl", environment()).arg("-e").arg(script),
        Ready::Socket(path.clone()),
    );
    socket.removing = vec![path.clone()];
    let socket = Service::start(&processes, socket, &Cancel::new()).unwrap();
    assert!(path.exists());
    socket.close();
    assert!(!path.exists());
}

#[test]
fn a_service_that_never_comes_says_why() {
    let processes = processes();
    let script = "echo 'no such host' >&2; exit 7";
    match Service::start(&processes, service(shell(script), Ready::line(|_| false)), &Cancel::new())
    {
        Err(ServiceError::Ended { exit, said }) => {
            assert_eq!((exit, said.trim()), (Exit::Code(7), "no such host"));
        }
        other => panic!("{other:?}"),
    }
    let mut slow = service(shell("echo waiting >&2; sleep 1000"), Ready::line(|_| false));
    slow.timeout = Duration::from_millis(200);
    let slow = Service::start(&processes, slow, &Cancel::new());
    assert!(
        matches!(&slow, Err(ServiceError::NotReady { said }) if said.trim() == "waiting"),
        "{slow:?}"
    );
    let cancel = Cancel::new();
    cancel.cancel();
    let cancelled =
        Service::start(&processes, service(shell("sleep 1000"), Ready::line(|_| false)), &cancel);
    assert!(matches!(cancelled, Err(ServiceError::Process(ProcessError::Cancelled))));
    eventually("nothing is left", || processes.running().is_empty());
}

#[test]
fn uses_that_come_while_one_opens_share_it_and_a_dead_one_is_opened_again() {
    let processes = processes();
    let pool: Arc<Pool<&str, Service>> = Arc::default();
    let opened: Arc<Mutex<usize>> = Arc::default();
    let using = || {
        let (pool, opened, processes) = (pool.clone(), opened.clone(), processes.clone());
        move || {
            pool.get("host", || {
                *opened.lock().unwrap() += 1;
                let start = service(
                    shell("sleep 0.1; echo up; exec sleep 1000"),
                    Ready::line(|line| line == "up"),
                );
                Service::start(&processes, start, &Cancel::new())
            })
            .unwrap()
        }
    };
    let uses: Vec<_> = (0..8).map(|_| std::thread::spawn(using())).collect();
    let uses: Vec<_> = uses.into_iter().map(|used| used.join().unwrap()).collect();
    assert!(uses.iter().all(|used| used.child().id() == uses[0].child().id()));
    assert_eq!(*opened.lock().unwrap(), 1);
    assert_eq!(pool.existing(&"host").unwrap().child().id(), uses[0].child().id());
    assert!(pool.existing(&"other").is_none(), "nothing is opened by asking");
    end(uses[0].child().id());
    uses[0].child().wait();
    assert!(pool.existing(&"host").is_none(), "a dead one isn't handed out");
    let again = using()();
    assert_ne!(again.child().id(), uses[0].child().id());
    pool.close_all();
    eventually("closed", || !again.is_running());
}

// The runner

#[test]
fn a_runner_runs_so_many_at_once_and_a_dropped_run_stops() {
    let folder = tempfile::tempdir().unwrap();
    let runner = Runner::new(&processes(), 2);
    let started = Instant::now();
    let runs: Vec<_> = (0..4).map(|_| runner.run(Run::new(shell("sleep 0.3")))).collect();
    for run in runs {
        assert_eq!(run.wait().unwrap().exit, Exit::Code(0));
    }
    assert!(started.elapsed() >= Duration::from_millis(600), "two at a time");

    let run =
        runner.run(Run::new(shell("echo $$ > pid; exec sleep 1000").directory(folder.path())));
    let id = written(&folder.path().join("pid"));
    drop(run);
    eventually("stopped", || !id.is_running());
}

#[test]
fn a_program_is_found_as_a_shell_finds_it() {
    let folder = tempfile::tempdir().unwrap();
    let environment =
        environment().with("PATH", format!("{}:/usr/bin:/bin", folder.path().display()));
    fs::write(folder.path().join("sh"), "not executable").unwrap();
    let found = find_program("sh", &environment).unwrap();
    assert!([PathBuf::from("/bin/sh"), "/usr/bin/sh".into()].contains(&found), "{found:?}");
    assert_eq!(find_program("no-such-program", &environment), None);
}

// Terminals

/// Reads until `word` was written.
#[track_caller]
fn read_until(reader: &mut impl Read, word: &str) -> String {
    let mut said = Vec::new();
    let mut buffer = [0; 1024];
    while !String::from_utf8_lossy(&said).contains(word) {
        let count = reader.read(&mut buffer).unwrap();
        assert!(count > 0, "ended before {word:?}: {}", String::from_utf8_lossy(&said));
        said.extend(&buffer[..count]);
    }
    String::from_utf8_lossy(&said).into_owned()
}

/// Reads until the shell waits at its prompt, `$ `, again. What is written
/// before that may be lost: it is setting the terminal for its line.
#[track_caller]
fn read_to_prompt(reader: &mut impl Read) -> String {
    let mut said = read_until(reader, "$ ");
    while !said.ends_with("$ ") {
        said += &read_until(reader, "$ ");
    }
    said
}

#[test]
fn a_shell_has_a_terminal_of_its_own() {
    let processes = processes();
    let size = PtySize { rows: 30, columns: 100, width: 800, height: 600 };
    let environment = environment().with("PS1", "$ ").with("TERM", "xterm");
    let pty = processes.open_pty(Command::new("/bin/sh", environment).arg("-i"), size).unwrap();
    let (mut reader, mut writer) = (pty.reader(), pty.writer());
    read_to_prompt(&mut reader);
    assert_eq!(pty.foreground(), Some(pty.id().pid()), "the shell's own at its prompt");
    assert_eq!(pty.size().unwrap(), size);

    writer.write_all(b"stty size; tty\r").unwrap();
    let said = read_to_prompt(&mut reader);
    assert!(said.contains("30 100") && said.contains("/dev/"), "{said}");
    assert!(pty.device().starts_with("/dev"));

    pty.resize(PtySize::cells(40, 120)).unwrap();
    writer.write_all(b"stty size\r").unwrap();
    // The prompt is written again for the new size, before the answer or not.
    let said = read_until(&mut reader, "40 120");
    if !said.ends_with("$ ") {
        read_to_prompt(&mut reader);
    }

    // A command in front has the terminal; Ctrl-C reaches it, not the shell.
    writer.write_all(b"sleep 1000\r").unwrap();
    eventually("sleep in front", || pty.foreground().is_some_and(|group| group != pty.id().pid()));
    writer.write_all(&[3]).unwrap();
    eventually("the shell again", || pty.foreground() == Some(pty.id().pid()));

    writer.write_all(b"exit 9\r").unwrap();
    // To the end before the exit is waited for, as a terminal reads.
    reader.read_to_end(&mut Vec::new()).unwrap();
    assert_eq!(pty.wait(), Exit::Code(9));
}

#[test]
fn hanging_up_ends_the_shell_and_whoever_waits() {
    let folder = tempfile::tempdir().unwrap();
    let processes = processes();
    let stubborn = "stty raw -echo; trap '' HUP; echo $$ > shell; while :; do sleep 0.1; done";
    for script in ["stty raw -echo; echo $$ > shell; exec sleep 1000", stubborn] {
        let _ = fs::remove_file(folder.path().join("shell"));
        let pty = processes
            .open_pty(shell(script).directory(folder.path()), PtySize::cells(24, 80))
            .unwrap();
        let shell = written(&folder.path().join("shell"));
        let mut reader = pty.reader();
        let reads = std::thread::spawn(move || reader.read_to_end(&mut Vec::new()));
        // A paste that nobody reads fills the terminal and blocks (raw: when
        // the system edits the line, macOS drops what is too long for it).
        let mut writer = pty.writer();
        let writes = std::thread::spawn(move || writer.write_all(&vec![b'x'; 1 << 20]));
        std::thread::sleep(Duration::from_millis(50));
        drop(pty);
        reads.join().unwrap().unwrap();
        assert!(writes.join().unwrap().is_err());
        eventually("ended", || !shell.is_running());
    }
}

/// macOS keeps a program that ends until its last words are read.
#[test]
fn unread_words_keep_nothing_alive() {
    let folder = tempfile::tempdir().unwrap();
    let words = "echo $$ > shell; trap '' HUP; while :; do echo many words; done";
    for quits in [false, true] {
        let _ = fs::remove_file(folder.path().join("shell"));
        let processes = processes();
        let pty = processes
            .open_pty(shell(words).directory(folder.path()), PtySize::cells(24, 80))
            .unwrap();
        let shell = written(&folder.path().join("shell"));
        // One end of the terminal is kept open.
        let writer = pty.writer();
        if quits {
            processes.shutdown(Duration::from_millis(200));
        } else {
            drop(pty);
        }
        eventually("ended", || !shell.is_running());
        eventually("collected", || processes.running().is_empty());
        drop(writer);
    }
}

#[test]
fn a_terminal_that_cannot_start_leaves_nothing() {
    let missing = processes()
        .open_pty(Command::new("/nonexistent/sh", environment()), PtySize::cells(24, 80));
    assert!(matches!(missing, Err(ProcessError::Start { .. })), "{missing:?}");
}

/// Whatever this test itself was started with.
#[test]
fn an_isolated_child_has_its_own_home_and_git_no_way_to_the_keychain() {
    use overterm_platform::{App, Folder, Platform};
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let home = platform.folders().path(Folder::Home);
    let shell = |script: &str| {
        let command = Command::new("/bin/sh", platform.environment()).arg("-c").arg(script);
        text(&run(Run::new(command)).stdout).to_owned()
    };
    assert_eq!(Path::new(&shell("echo ~")), home);
    // The shell adds a few of its own (PWD, SHLVL, _).
    assert_eq!(shell("echo $SSH_AUTH_SOCK$KUBECONFIG$XDG_RUNTIME_DIR"), "");
    if find_program("git", &platform.environment()).is_some() {
        assert_eq!(shell("cd / && git config --get-all credential.helper"), "");
        assert_eq!(
            shell("cd / && git config --global probe.set yes && cat ~/.gitconfig").lines().count(),
            2
        );
    }
}

/// As it is while it is installed, or while another start has forked and not gone on.
#[cfg(target_os = "linux")]
#[test]
fn a_program_that_is_being_written_is_waited_for() {
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let program = folder.path().join("acme");
    fs::copy(HELPER, &program).unwrap();
    let writer = fs::File::options().append(true).open(&program).unwrap();
    let closes = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(writer);
    });
    let command = || Command::new(&program, environment()).args(["read", "/dev/null"]);
    let ended = processes().run(Run::new(command()), &Cancel::new()).unwrap();
    assert_eq!(ended.exit, Exit::Code(0));
    closes.join().unwrap();

    // For good, it is an error after a while.
    let _writer = fs::File::options().append(true).open(&program).unwrap();
    let refused = processes().run(Run::new(command()), &Cancel::new());
    assert!(matches!(refused, Err(ProcessError::Start { .. })), "{refused:?}");
}
