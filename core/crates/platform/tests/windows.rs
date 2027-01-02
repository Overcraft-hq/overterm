//! Processes and terminals on Windows, on real programs: what
//! `tests/processes.rs` and `tests/warden.rs` check elsewhere, by meaning.
//! None of the machine's own programs is needed but `cmd.exe`.
#![cfg(windows)]

mod console;

use std::fs::{self, File};
use std::io::{BufRead, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use console::shown;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{
    Began, Cancel, Command, Confined, Environment, Exit, Finished, Insist, Keep, Leftovers,
    Outcome, Pressed, ProcessError, ProcessId, Processes, PtyReader, PtySize, Ready, Run, Runner,
    Service, ServiceError, ServiceStart, Signal, Stopped, Stream, find_program,
};
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, TerminateProcess,
};

const HELPER: &str = env!("CARGO_BIN_EXE_overterm-platform-helper");

/// What a program ends with that hears Ctrl-Break and does nothing about it.
const BROKEN: Exit = Exit::Code(0xC000_013A_u32.cast_signed());
const KILLED: Exit = Exit::Code(137);

fn processes() -> Processes {
    Processes::new(Guard::Program(HELPER.into())).unwrap()
}

fn environment() -> Environment {
    let root = std::env::var_os("SystemRoot").unwrap();
    let system = Path::new(&root).join("System32");
    Environment::empty().with("SystemRoot", &root).with("PATH", system)
}

fn helper(arguments: &[&str]) -> Command {
    Command::new(HELPER, environment()).args(arguments.iter().copied())
}

fn cmd() -> Command {
    Command::new(find_program("cmd", &environment()).unwrap(), environment())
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

fn named(folder: &Path, name: &str) -> Option<ProcessId> {
    ProcessId::of(fs::read_to_string(folder.join(name)).ok()?.trim().parse().ok()?)
}

/// The process whose number a program wrote to a file.
#[track_caller]
fn written(folder: &Path, name: &str) -> ProcessId {
    eventually(&format!("{name} names a process"), || named(folder, name).is_some());
    named(folder, name).unwrap()
}

// Runs

/// A folder of the test's own. Windows removes none that a program was started
/// in while that is there, and one that is ended takes a moment to be gone.
struct Desk(PathBuf);

impl Desk {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap().keep())
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let is_gone = || std::fs::remove_dir_all(&self.0).is_ok();
        for _ in 0..250 {
            if is_gone() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!("{} is left: a program is still in it", self.0.display());
    }
}

#[test]
fn its_output_and_exit_are_told() {
    let done = run(Run::new(helper(&["say", "out", "err", "3"])));
    assert_eq!((done.exit, done.stopped), (Exit::Code(3), None));
    assert_eq!((text(&done.stdout), text(&done.stderr)), ("out", "err"));
    assert!(!done.stdout_cut && !done.stderr_cut);
    let done = run(Run::new(helper(&["crash"])));
    assert!(matches!(done.exit, Exit::Code(code) if code < 0), "{}", done.exit);
}

#[test]
fn what_cannot_start_is_told_apart() {
    let folder = Desk::new();
    let start = |command| processes().run(Run::new(command), &Cancel::new()).unwrap_err();
    let missing = start(Command::new(r"C:\nonexistent\program.exe", environment()));
    assert!(matches!(missing, ProcessError::Start { .. }), "{missing:?}");
    let nowhere = start(helper(&["folder"]).directory(r"C:\nonexistent"));
    assert!(matches!(nowhere, ProcessError::NoFolder { .. }), "{nowhere:?}");
    let file = folder.path().join("plain.exe");
    fs::write(&file, "").unwrap();
    assert!(matches!(start(Command::new(&file, environment())), ProcessError::Start { .. }));
    assert!(matches!(start(Command::new("cmd.exe", environment())), ProcessError::Refused(_)));
    let script = folder.path().join("script.CMD");
    assert!(matches!(start(Command::new(&script, environment())), ProcessError::Start { .. }));
    fs::write(&script, "@echo off").unwrap();
    let lines = start(Command::new(&script, environment()).arg("two\r\nlines"));
    assert!(matches!(lines, ProcessError::Refused(_)), "cmd would read only the first");
}

const ODD: [&str; 13] = [
    "plain",
    "two words",
    "",
    r"C:\a b\",
    r#"say "hi""#,
    r#"\\"x\"#,
    "%PATH%",
    "100% %",
    "a&b|c>d^e",
    r#"" & echo "no"#,
    "!PATH! (x)",
    "ığüşöç 日本 👩‍💻",
    "tab\there",
];

fn told(words: &[&str]) -> String {
    words.iter().map(|word| format!("[{word}]\n")).collect()
}

#[test]
fn arguments_arrive_as_they_were_given() {
    let done = run(Run::new(helper(&["arguments"]).args(ODD).arg("line\nline")));
    let expected = told(&ODD) + "[line\nline]\n";
    assert_eq!(String::from_utf8(done.stdout).unwrap(), expected);
    // cmd's own rules, for what is written for it.
    let done = run(Run::new(cmd().raw(r#"/d /s /c "echo "a b"& echo c""#)));
    assert_eq!(text(&done.stdout), "\"a b\"\r\nc");
}

/// A script of somebody's own is run by `cmd.exe`, and one of npm's not at all.
#[test]
fn arguments_arrive_through_a_script_too() {
    let folder = Desk::new();
    // A path that `cmd` would read something into.
    let programs = folder.path().join("a & b 100%x% (1)");
    fs::create_dir_all(&programs).unwrap();
    let mut path = programs.as_os_str().to_owned();
    path.push(";");
    path.push(environment().get("PATH").unwrap());
    let environment = environment().with("PATH", path).with("x", "y");
    let write = |name: &str, text: &str| fs::write(programs.join(name), text).unwrap();
    let start = |name: &str| {
        let program = find_program(name, &environment).unwrap();
        assert_eq!(program, programs.join(format!("{name}.cmd")));
        Command::new(program, environment.clone())
    };
    write("own.cmd", &format!("@echo off\r\nset A=1\r\n\"{HELPER}\" arguments %*\r\n"));
    let done = run(Run::new(start("own").args(ODD)));
    assert_eq!(String::from_utf8_lossy(&done.stdout), told(&ODD));

    fs::copy(HELPER, programs.join("node.exe")).unwrap();
    // Without an ending it is for another shell.
    write("tool", "#!/bin/sh");
    write(
        "tool.cmd",
        "@ECHO off\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n\
         ) ELSE (\r\n  SET \"_prog=node\"\r\n)\r\n\
         endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \
         \"%_prog%\" arguments \"%dp0%\\lib\\cli.js\" %*\r\n",
    );
    write("again.cmd", "@\"%~dp0\\tool.cmd\"   %*\r\n");
    let script = programs.join("lib").join("cli.js");
    let expected = told(&[script.to_str().unwrap()]) + &told(&ODD) + "[line\nline]\n";
    for name in ["tool", "again"] {
        let done = run(Run::new(start(name).args(ODD).arg("line\nline")));
        assert_eq!(String::from_utf8_lossy(&done.stdout), expected, "{name}");
    }
    write("round.cmd", "@\"%~dp0\\round.cmd\" %*\r\n");
    let round = processes().run(Run::new(start("round")), &Cancel::new());
    assert!(matches!(round, Err(ProcessError::Refused(_))));
}

#[test]
fn it_has_the_environment_and_folder_it_is_given_and_no_other() {
    let folder = Desk::new();
    let given = Environment::empty().with("ONLY", "this").with("SystemRoot", r"C:\Windows");
    let command = Command::new(HELPER, given).arg("environment");
    assert_eq!(text(&run(Run::new(command)).stdout), "ONLY=this\nSystemRoot=C:\\Windows");
    // The long form of a path is no folder to many a program.
    let real = folder.path().canonicalize().unwrap();
    assert!(real.to_str().unwrap().starts_with(r"\\?\"));
    let done = run(Run::new(cmd().args(["/d", "/c", "cd"]).directory(&real)));
    let said = PathBuf::from(text(&done.stdout));
    assert!(!said.to_str().unwrap().starts_with(r"\\?\"), "{said:?}");
    assert_eq!(said.canonicalize().unwrap(), real);
}

#[test]
fn input_is_written_and_a_program_that_reads_none_is_no_trouble() {
    let input = vec![b'x'; 1 << 20];
    let done = run(Run::new(helper(&["cat"])).input(input.clone()));
    assert_eq!(done.stdout, input, "both ways at once, more than a pipe holds");
    let done = run(Run::new(helper(&["say", "", "", "0"])).input(input));
    assert_eq!(done.exit, Exit::Code(0));
    let done = run(Run::new(helper(&["cat"])));
    assert_eq!((done.exit, done.stdout.len()), (Exit::Code(0), 0), "without input there is none");
}

#[test]
fn a_hung_tool_ends_at_its_time() {
    let folder = Desk::new();
    let started = Instant::now();
    let command = helper(&["asked", "pid", "0"]).directory(folder.path());
    let done = run(Run::new(command)
        .timeout(Some(Duration::from_secs(1)))
        .stopped_by(Signal::Terminate, Duration::from_millis(500)));
    assert_eq!((done.stopped, done.exit), (Some(Stopped::TimedOut), KILLED));
    assert_eq!(text(&done.stdout), "break", "it was asked first");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn much_of_both_streams_blocks_nothing() {
    let done = run(Run::new(helper(&["much", "4000"])).keep_stderr(Keep::Last(100)));
    assert_eq!(done.stdout.len(), 4000 * 41);
    assert_eq!(done.stderr.len(), 100);
    assert!(done.stderr_cut && !done.stdout_cut);
}

#[test]
fn a_limit_stops_the_tool_and_keeps_what_came() {
    let done = run(Run::new(helper(&["forever", "line"])).keep_stdout(Keep::FirstThenStop(1000)));
    assert_eq!((done.stopped, done.exit), (Some(Stopped::HadEnough), BROKEN));
    assert_eq!(done.stdout.len(), 1000);
    assert!(done.stdout_cut);
}

#[test]
fn output_is_heard_as_it_comes() {
    let folder = Desk::new();
    let go = folder.path().join("go");
    let heard: Arc<Mutex<Vec<u8>>> = Arc::default();
    let (hears, go_when_heard) = (heard.clone(), go.clone());
    // It goes on only once its first line was heard.
    let command = helper(&["until", "first", go.to_str().unwrap()]);
    let done = run(Run::new(command).on_stderr(move |bytes| {
        hears.lock().unwrap().extend(bytes);
        fs::write(&go_when_heard, "").unwrap();
    }));
    assert_eq!(done.exit, Exit::Code(0));
    assert_eq!(text(&heard.lock().unwrap()), "first\nsecond");
}

#[test]
fn a_cancel_stops_it_and_one_before_the_start_lets_nothing_start() {
    let folder = Desk::new();
    let file = folder.path().join("pid");
    let cancel = Cancel::new();
    let (cancels, seen) = (cancel.clone(), file.clone());
    std::thread::spawn(move || {
        eventually("started", || seen.exists());
        cancels.cancel();
    });
    let command = || helper(&["asked", "pid", "4"]).directory(folder.path());
    let stopped = Run::new(command()).stopped_by(Signal::Interrupt, Duration::from_secs(5));
    let done = processes().run(stopped, &cancel).unwrap();
    assert_eq!((done.stopped, done.exit), (Some(Stopped::Cancelled), Exit::Code(4)));
    assert_eq!(text(&done.stdout), "break");

    fs::remove_file(&file).unwrap();
    let again = processes().run(Run::new(command()), &cancel);
    assert!(matches!(again, Err(ProcessError::Cancelled)));
    assert!(!file.exists());
}

/// Nobody to press Ctrl-Break: it isn't waited for in vain.
#[test]
fn what_cannot_be_asked_is_killed_at_once() {
    let folder = Desk::new();
    let nobody = Processes::new(Guard::Nobody).unwrap();
    let started = Instant::now();
    let command = helper(&["asked", "pid", "4"]).directory(folder.path());
    let run = Run::new(command)
        .timeout(Some(Duration::from_millis(300)))
        .stopped_by(Signal::Interrupt, Duration::from_secs(60));
    let done = nobody.run(run, &Cancel::new()).unwrap();
    assert_eq!((done.stopped, done.exit), (Some(Stopped::TimedOut), KILLED));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn who_insists_on_what_cannot_be_asked_ends_it_at_once() {
    let folder = Desk::new();
    let (nobody, insist) = (Processes::new(Guard::Nobody).unwrap(), Insist::new());
    let command = helper(&["asked", "pid", "4"]).directory(folder.path());
    let run = Run::new(command)
        .stopped_by(Signal::Interrupt, Duration::from_secs(60))
        .insisted_by(&insist, Duration::from_secs(60));
    let running = Runner::new(&nobody, 1).run(run);
    let id = written(folder.path(), "pid");
    let pressed = Instant::now();
    assert_eq!(insist.press(), Pressed::Heard);
    let done = running.wait().unwrap();
    assert_eq!((done.stopped, done.exit), (Some(Stopped::Cancelled), KILLED));
    assert!(!id.is_running() && pressed.elapsed() < Duration::from_secs(5));
}

/// One that writes, or holds a lock, is never left half done.
#[test]
fn an_uncancellable_run_goes_to_its_end() {
    let folder = Desk::new();
    let cancel = Cancel::new();
    let cancels = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        cancels.cancel();
    });
    let command = helper(&["wait", "pid", "0.5"]).directory(folder.path());
    let done = processes().run(Run::new(command).uncancellable(), &cancel).unwrap();
    assert_eq!((done.stopped, text(&done.stdout)), (None, "whole"));
}

#[test]
fn what_it_leaves_behind_is_swept_or_left_as_asked() {
    let folder = Desk::new();
    let left = |name: &str| helper(&["leave", name]).directory(folder.path());
    run(Run::new(left("swept")));
    eventually("swept", || named(folder.path(), "swept").is_none());
    // It holds the pipes, and the run ends all the same.
    let started = Instant::now();
    let done = run(Run::new(left("left")).leftovers(Leftovers::Leave));
    assert_eq!((done.exit, text(&done.stdout)), (Exit::Code(0), "out"));
    assert!(started.elapsed() < Duration::from_secs(5));
    let left = written(folder.path(), "left");
    std::thread::sleep(Duration::from_millis(100));
    assert!(left.is_running());
    assert!(left.kill_session());
    eventually("ended", || !left.is_running());
}

#[test]
fn a_listener_that_panics_leaves_nothing_running() {
    let folder = Desk::new();
    let command = helper(&["leave", "pid"]).directory(folder.path());
    let panicked = std::panic::catch_unwind(|| {
        let seen = folder.path().join("pid");
        run(Run::new(command).on_stdout(move |_| {
            while !seen.exists() {}
            panic!("on purpose")
        }))
    });
    assert!(panicked.is_err());
    eventually("gone", || named(folder.path(), "pid").is_none());
}

// What a child is given

#[test]
fn no_handle_leaks() {
    use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    let folder = Desk::new();
    let file = File::create(folder.path().join("open")).unwrap();
    // Inheritable, as a library may leave one.
    #[allow(unsafe_code, reason = "making a leak to look for")]
    // SAFETY: the handle is open.
    unsafe {
        SetHandleInformation(
            HANDLE(file.as_raw_handle()),
            HANDLE_FLAG_INHERIT.0,
            HANDLE_FLAG_INHERIT,
        )
    }
    .unwrap();
    let number = (file.as_raw_handle() as usize).to_string();
    assert_eq!(text(&run(Run::new(helper(&["handle", &number]))).stdout), "false");
}

/// Whatever becomes of the app: only the child has it open here.
#[test]
fn a_file_a_child_keeps_open_is_nobodys_to_change() {
    let folder = Desk::new();
    let file = folder.path().join("file");
    fs::write(&file, "as it is").unwrap();
    let open = File::options().read(true).share_mode(FILE_SHARE_READ.0).open(&file).unwrap();
    let processes = processes();
    let command = helper(&["wait", "pid", "1000"]).directory(folder.path()).keeps_open(open);
    let child = processes.spawn(command).unwrap();
    written(folder.path(), "pid");
    for refused in [
        fs::write(&file, "another"),
        fs::remove_file(&file),
        fs::rename(&file, folder.path().join("elsewhere")),
    ] {
        assert_eq!(refused.unwrap_err().raw_os_error(), Some(ERROR_SHARING_VIOLATION.0 as i32));
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "as it is");
    child.signal(Signal::Kill).unwrap();
    child.wait();
    eventually("free again", || fs::write(&file, "another").is_ok());

    let kept = || helper(&["say", "", "", "0"]).keeps_open(File::open(&file).unwrap());
    let refused = processes.open_pty(kept(), PtySize::cells(24, 80));
    assert!(matches!(refused, Err(ProcessError::Refused(_))));
    let bounds = Confined { memory: 1 << 30, processor: Duration::from_secs(60) };
    let refused = processes.spawn(kept().confined(bounds));
    assert!(matches!(refused, Err(ProcessError::Refused(_))));
}

// Children

#[test]
fn a_child_is_talked_to_while_it_runs() {
    let processes = processes();
    let command = helper(&["cat"]).stdin(Stream::Piped).stdout(Stream::Piped);
    let command = command.purpose("an echo");
    let mut child = processes.spawn(command).unwrap();
    let (mut stdin, stdout) = (child.take_stdin().unwrap(), child.take_stdout().unwrap());
    let mut lines = std::io::BufReader::new(stdout).lines();
    for word in ["one", "two"] {
        writeln!(stdin, "{word}").unwrap();
        assert_eq!(lines.next().unwrap().unwrap(), word);
    }
    assert!(child.is_running());
    assert_eq!(processes.running(), [child.id()]);
    assert_eq!(processes.purposes(), [(child.id(), "an echo".to_owned())]);
    assert_eq!(child.id().program().unwrap().file_name(), Path::new(HELPER).file_name());
    drop(stdin);
    assert_eq!(child.wait(), Exit::Code(0));
    assert!(lines.next().is_none());
}

/// Windows confines a program only with a container's profile in the registry
/// of whoever runs this, for as long as the test does. So these run where
/// somebody has said that they may, one at a time.
fn may_confine() -> Option<Confining> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if std::env::var_os("OVERTERM_CONFINED_TESTS").is_none() {
        eprintln!("skipped: OVERTERM_CONFINED_TESTS isn't set");
        return None;
    }
    Some(Confining(ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)))
}

/// The first of a test's, so the last to go: however the test went, nothing is
/// left when it is over.
struct Confining(#[expect(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Drop for Confining {
    fn drop(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while profile() != (false, false) {
            if Instant::now() > deadline {
                assert!(std::thread::panicking(), "{:?} of the container is left", profile());
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Whether the container has its folder, and its keys.
fn profile() -> (bool, bool) {
    let name = "overterm.confined.isolated";
    let folder = std::env::var_os("LOCALAPPDATA").unwrap();
    let folder = Path::new(&folder).join("Packages").join(name);
    let keys = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppContainer\Mappings";
    let asked = std::process::Command::new("reg.exe")
        .args(["query", keys, "/s", "/d", "/f", name])
        .output();
    (folder.exists(), asked.unwrap().status.success())
}

/// As much as a small program needs.
const BOUNDS: Confined = Confined { memory: 256 << 20, processor: Duration::from_secs(60) };

#[test]
fn a_confined_program_has_its_streams_and_no_way_out() {
    let Some(_one) = may_confine() else { return };
    let folder = Desk::new();
    fs::write(folder.path().join("file"), "in").unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let datagrams = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    datagrams.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    let other = datagrams.local_addr().unwrap().port().to_string();
    let came = || datagrams.recv(&mut [0; 8]).is_ok();
    // It has the `SystemRoot` that the network asks for.
    let command = || helper(&["ways-out", folder.path().to_str().unwrap(), &port, &other]);
    let ways = ["reading", "listing", "writing", "connecting", "programs"];
    let all = |answer| ways.map(|way| format!("{way}: {answer}")).join("\n");
    let said = |command| {
        let done = run(Run::new(command));
        assert_eq!(done.exit, Exit::Code(0), "{}", text(&done.stderr));
        text(&done.stdout).to_owned()
    };
    assert_eq!((said(command()), came()), (all("open"), true), "without it");
    fs::remove_file(folder.path().join("written")).unwrap();
    assert_eq!((said(command().confined(BOUNDS)), came()), (all("refused"), false));
    assert!(!folder.path().join("written").exists());

    let input = vec![b'x'; 1 << 20];
    let done = run(Run::new(helper(&["cat"]).confined(BOUNDS)).input(input.clone()));
    assert_eq!(done.stdout, input);
}

#[test]
fn a_confined_programs_container_is_there_while_anybody_needs_it() {
    let Some(_one) = may_confine() else { return };
    let processes = processes();
    let folder = Desk::new();
    let start = || processes.spawn(helper(&["ready", "word"]).confined(BOUNDS)).unwrap();
    let end = |child: overterm_platform::process::Child| {
        child.close();
        assert_eq!(child.wait_for(Duration::from_secs(10)), Some(KILLED));
        drop(child);
        std::thread::sleep(Duration::from_millis(300));
    };
    let (first, second) = (start(), start());
    assert_eq!(profile(), (true, true));
    end(first);
    assert_eq!(profile(), (true, true), "the second runs");
    let file = folder.path().join("other");
    let other = environment().with("OVERTERM_ISOLATED", "1");
    let other = Command::new(HELPER, other).args(["confine", file.to_str().unwrap()]);
    let other = processes.spawn(other).unwrap();
    eventually("another process has one", || file.exists());
    end(second);
    assert_eq!(profile(), (true, true), "the other process has one");
    // One that dies takes nothing away, and the next does it.
    other.signal(Signal::Kill).unwrap();
    assert_eq!(other.wait_for(Duration::from_secs(10)), Some(KILLED));
    drop(other);
    assert_eq!(profile(), (true, true), "nobody was there to do it");
    end(start());
}

/// Their container comes and goes under them, with every one that ends while
/// no other runs.
#[test]
fn many_confined_programs_start_at_once_and_one_after_the_other() {
    let Some(_one) = may_confine() else { return };
    let processes = processes();
    std::thread::scope(|scope| {
        for thread in 0..6 {
            let processes = &processes;
            scope.spawn(move || {
                for turn in 0..20 {
                    let child = processes.spawn(helper(&["ready", "word"]).confined(BOUNDS));
                    let child = child.unwrap_or_else(|error| panic!("{thread} {turn}: {error:?}"));
                    std::thread::sleep(Duration::from_millis(thread * 7 + turn));
                    child.close_within(Duration::ZERO);
                }
            });
        }
    });
}

#[test]
fn a_confined_program_has_no_more_than_its_bounds() {
    let Some(_one) = may_confine() else { return };
    let take = |megabytes| {
        let done = run(Run::new(helper(&["take", megabytes]).confined(BOUNDS)));
        text(&done.stdout).to_owned()
    };
    assert_eq!((take("100"), take("300")), ("given".to_owned(), "refused".to_owned()));
    let processes = processes();
    let short = Confined { processor: Duration::from_millis(200), ..BOUNDS };
    let child = processes.spawn(helper(&["busy"]).confined(short)).unwrap();
    // `STATUS_QUOTA_EXCEEDED`.
    let ended = Exit::Code(0xC000_0044_u32.cast_signed());
    assert_eq!(child.wait_for(Duration::from_secs(60)), Some(ended));
}

#[test]
fn a_confined_program_is_killed_when_it_is_closed_and_nothing_else_than_a_child() {
    let Some(_one) = may_confine() else { return };
    let processes = processes();
    let command = || helper(&["ready", "word"]).confined(BOUNDS);
    let child = processes.spawn(command()).unwrap();
    assert!(child.signal(Signal::Terminate).is_err());
    child.close();
    assert_eq!(child.wait_for(Duration::from_secs(10)), Some(KILLED));
    let size = PtySize::cells(24, 80);
    assert!(matches!(processes.open_pty(command(), size), Err(ProcessError::Refused(_))));
    assert!(matches!(processes.hold_detached(command()), Err(ProcessError::Refused(_))));
    let run = processes.run(Run::new(command()).let_go_when_quitting(), &Cancel::new());
    assert!(matches!(run, Err(ProcessError::Refused(_))));
}

const FAMILY: [&str; 4] = ["family", "orphan", "stubborn", "console"];

#[test]
fn what_it_started_ends_with_it() {
    let folder = Desk::new();
    let processes = processes();
    let child = processes.spawn(helper(&["family", "."]).directory(folder.path())).unwrap();
    written(folder.path(), "family");
    let started = FAMILY.map(|name| written(folder.path(), name));
    let away = written(folder.path(), "away");
    let id = child.id();
    // The walk finds those whose parents still run.
    let found = id.session();
    assert!(found.contains(&started[2]) && found.contains(&away) && !found.contains(&started[1]));
    child.close_within(Duration::from_millis(300));
    for one in started.iter().chain([&id]) {
        eventually(&format!("{one} ends"), || !one.is_running());
    }
    eventually("let go of", || processes.running().is_empty());
    // It asked to be apart, as a daemon does.
    assert!(away.is_running());
    away.kill_session();
}

#[test]
fn what_cannot_be_sent_says_why() {
    let folder = Desk::new();
    let child = processes().spawn(helper(&["asked", "pid", "6"]).directory(folder.path())).unwrap();
    written(folder.path(), "pid");
    let why = Signal::Suspend.unavailable().unwrap();
    assert_eq!(child.signal(Signal::Suspend).unwrap_err().to_string(), why);
    assert!(child.signal(Signal::HangUp).is_err());
    assert_eq!(Signal::Interrupt.unavailable(), None);
    child.signal(Signal::Interrupt).unwrap();
    assert_eq!(child.wait_for(Duration::from_secs(10)), Some(Exit::Code(6)));
    child.signal(Signal::Interrupt).unwrap();
    child.signal(Signal::Kill).unwrap();
}

#[test]
fn quitting_ends_everything_and_lets_nothing_start() {
    let folder = Desk::new();
    let processes = processes();
    let command = |arguments: &[&str]| helper(arguments).directory(folder.path());
    let child = processes.spawn(command(&["wait", "child", "1000"])).unwrap();
    let pty =
        processes.open_pty(command(&["wait", "terminal", "1000"]), PtySize::cells(24, 80)).unwrap();
    let run_on = |arguments: &[&str], uncancellable: bool| {
        let (processes, run) = (processes.clone(), Run::new(command(arguments)));
        let run = run.stopped_by(Signal::Interrupt, Duration::from_secs(5));
        let run = if uncancellable { run.uncancellable() } else { run };
        std::thread::spawn(move || processes.run(run, &Cancel::new()).unwrap())
    };
    let read = run_on(&["asked", "read", "5"], false);
    let write = run_on(&["wait", "write", "1.5"], true);
    for name in ["child", "terminal", "read", "write"] {
        written(folder.path(), name);
    }
    processes.shutdown(Duration::from_secs(5));
    assert!(!child.is_running() && pty.exit().is_some());
    let read = read.join().unwrap();
    assert_eq!((read.exit, read.stopped), (Exit::Code(5), Some(Stopped::Quit)));
    let write = write.join().unwrap();
    assert_eq!((text(&write.stdout), write.stopped), ("whole", None), "a write was waited for");
    let start = || command(&["folder"]);
    assert!(matches!(processes.spawn(start()), Err(ProcessError::Quitting)));
    assert!(matches!(processes.hold_detached(start()), Err(ProcessError::Quitting)));
    assert!(matches!(
        processes.open_pty(start(), PtySize::cells(24, 80)),
        Err(ProcessError::Quitting)
    ));
    assert!(matches!(
        processes.run(Run::new(start()), &Cancel::new()),
        Err(ProcessError::Quitting)
    ));
}

#[test]
fn a_write_past_the_grace_is_interrupted_when_quitting() {
    let folder = Desk::new();
    let processes = processes();
    let runs = processes.clone();
    let run = Run::new(helper(&["asked", "write", "6"]).directory(folder.path()))
        .uncancellable()
        .stopped_by(Signal::Interrupt, Duration::from_secs(5));
    let write = std::thread::spawn(move || runs.run(run, &Cancel::new()).unwrap());
    written(folder.path(), "write");
    let started = Instant::now();
    processes.shutdown(Duration::from_millis(300));
    let write = write.join().unwrap();
    assert_eq!((write.exit, write.stopped), (Exit::Code(6), Some(Stopped::Quit)));
    assert!(started.elapsed() < Duration::from_secs(3));
}

// Detached

#[test]
fn a_held_one_runs_only_when_let_go_and_is_found_again_by_its_id() {
    let folder = Desk::new();
    let processes = processes();
    let command = || helper(&["wait", "ran", "1000"]).directory(folder.path());
    let held = processes.hold_detached(command()).unwrap();
    let id = held.id();
    assert!(id.is_running());
    std::thread::sleep(Duration::from_millis(100));
    drop(held);
    assert!(!id.is_running());
    assert!(!folder.path().join("ran").exists());

    let held = processes.hold_detached(command()).unwrap();
    let kept = held.id().to_string();
    let detached = held.release().unwrap();
    assert_eq!(written(folder.path(), "ran"), detached.id());
    processes.shutdown(Duration::from_millis(100));
    drop((detached, processes));
    let found: ProcessId = kept.parse().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(found.is_running(), "quitting leaves it");
    assert_eq!(found.session()[0], found);
    assert!(found.program().is_some_and(|program| program == Path::new(HELPER)));
    assert!(found.kill_session());
    eventually("ended", || !found.is_running());
    assert_eq!((found.session(), found.program()), (vec![], None));

    let missing = Command::new(r"C:\nonexistent\x.exe", environment());
    let missing = self::processes().hold_detached(missing);
    assert!(matches!(missing, Err(ProcessError::Start { .. })));
}

/// As the app's next run asks it: by the id it finds in a file.
#[test]
fn one_an_earlier_run_started_can_be_interrupted() {
    let folder = Desk::new();
    let first = processes();
    let out = folder.path().join("out");
    let command = helper(&["asked", "asked", "6"])
        .directory(folder.path())
        .stdout(Stream::File(File::create(&out).unwrap()));
    let kept = first.hold_detached(command).unwrap().release().unwrap().id().to_string();
    written(folder.path(), "asked");
    first.shutdown(Duration::from_millis(100));
    drop(first);

    let next = processes();
    let found: ProcessId = kept.parse().unwrap();
    assert!(next.signal_session(&found, Signal::Suspend).is_err());
    assert!(next.signal_session(&found, Signal::HangUp).is_err());
    let another = ProcessId::current();
    let another = format!("{}.{}.0", found.pid(), another.to_string().split('.').nth(1).unwrap());
    let another: ProcessId = another.parse().unwrap();
    assert!(
        !next.signal_session(&another, Signal::Interrupt).unwrap(),
        "its number, another start"
    );
    assert!(found.is_running());
    assert!(next.signal_session(&found, Signal::Interrupt).unwrap());
    eventually("ended", || !found.is_running());
    assert_eq!(fs::read_to_string(&out).unwrap().trim(), "break", "it was asked, and once");
    for signal in [Signal::Interrupt, Signal::Kill] {
        assert!(!next.signal_session(&found, signal).unwrap(), "none is left");
    }
}

/// A job that somebody else has around the app, which ends all that is in it.
#[allow(unsafe_code, reason = "making a job and putting a program in it")]
fn around(app: &std::process::Child, lets_out: bool) -> OwnedHandle {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if lets_out {
        limits.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_BREAKAWAY_OK;
    }
    // SAFETY: the new handle is nobody else's, the structure is the one its
    // class is of, with its size, and the program's handle is open.
    unsafe {
        let job = CreateJobObjectW(None, None).unwrap();
        let owned = OwnedHandle::from_raw_handle(job.0);
        let (class, size) = (JobObjectExtendedLimitInformation, size_of_val(&limits) as u32);
        SetInformationJobObject(job, class, (&raw const limits).cast(), size).unwrap();
        AssignProcessToJobObject(job, HANDLE(app.as_raw_handle())).unwrap();
        owned
    }
}

#[test]
fn one_that_cannot_leave_a_job_around_the_app_ends_with_it_and_says_so() {
    let folder = Desk::new();
    // These tests may run in one themselves.
    let leaves_ours = processes().hold_detached(helper(&["folder"])).unwrap().outlives_the_app();
    for (name, lets_out) in [("kept", false), ("away", true)] {
        let mut app = std::process::Command::new(HELPER)
            .args(["detaches", name])
            .current_dir(folder.path())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map(App)
            .unwrap();
        let job = around(&app.0, lets_out);
        fs::write(folder.path().join(format!("{name}-go")), "").unwrap();
        let mut said = String::new();
        std::io::BufReader::new(app.0.stdout.take().unwrap()).read_line(&mut said).unwrap();
        assert_eq!(said.trim(), (lets_out && leaves_ours).to_string(), "{name}");
        let detached = written(folder.path(), name);
        drop(job);
        app.0.wait().unwrap();
        if lets_out {
            std::thread::sleep(Duration::from_millis(300));
            assert!(detached.is_running());
            detached.kill_session();
        }
        eventually(&format!("{name} ends"), || !detached.is_running());
    }
}

// Launched

/// The app as people have it, made for windows and without a console, and as it
/// is built to be worked on.
fn launching(folder: &Path) -> [Processes; 2] {
    let app = windowed(folder);
    [Guard::Program(app), Guard::Program(HELPER.into())].map(|guard| Processes::new(guard).unwrap())
}

#[test]
fn a_launched_program_has_all_that_is_its_own_and_its_end_is_written_down() {
    let folder = Desk::new();
    for (count, processes) in launching(folder.path()).iter().enumerate() {
        let at = |name: &str| folder.path().join(format!("{count}-{name}"));
        let stream = |name: &str| Stream::File(File::create(at(name)).unwrap());
        let command = helper(&["say", "two words", "", "3"])
            .directory(folder.path())
            .stdout(stream("out"))
            .stderr(stream("err"));
        let held = processes.hold_launched(command, &at("outcome"), "").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(Outcome::read(&at("outcome")).unwrap(), None);
        assert_eq!(held.release().unwrap().wait(), Exit::Code(3));
        let outcome = Outcome::read(&at("outcome")).unwrap();
        assert_eq!(outcome, Some(Outcome::Ended(Exit::Code(3))));
        assert_eq!(fs::read_to_string(at("out")).unwrap(), "two words");
        assert_eq!(fs::read_to_string(at("err")).unwrap(), "");
        let again = processes.hold_launched(helper(&["folder"]), &at("outcome"), "");
        assert!(matches!(again, Err(ProcessError::Refused(_))));

        let command = Command::new(HELPER, environment().with("MINE", "a variable"));
        let command = command.arg("environment").stdout(stream("variables"));
        processes.hold_launched(command, &at("second"), "").unwrap().release().unwrap().wait();
        let variables = fs::read_to_string(at("variables")).unwrap();
        let mut names: Vec<_> =
            variables.lines().filter_map(|line| line.split('=').next()).collect();
        names.sort_unstable();
        assert_eq!(names, ["MINE", "PATH", "SystemRoot"]);
    }
}

/// By its own run and by the next.
#[test]
fn a_launcher_passes_the_interrupt_on_and_waits_for_the_program() {
    let folder = Desk::new();
    for (count, processes) in launching(folder.path()).into_iter().enumerate() {
        for by_the_next in [false, true] {
            let name = |what: &str| format!("{count}-{by_the_next}-{what}");
            let at = |what: &str| folder.path().join(name(what));
            let command = helper(&["asked", &name("program"), "7"])
                .directory(folder.path())
                .stdout(Stream::File(File::create(at("out")).unwrap()));
            let launched =
                processes.hold_launched(command, &at("outcome"), "").unwrap().release().unwrap();
            let id: ProcessId = launched.id().to_string().parse().unwrap();
            let program = written(folder.path(), &name("program"));
            assert!(id.session().contains(&program));
            if by_the_next {
                drop(launched);
                assert!(self::processes().signal_session(&id, Signal::Interrupt).unwrap());
            } else {
                launched.signal(Signal::Interrupt).unwrap();
            }
            eventually("it ends", || !id.is_running());
            let outcome = Outcome::read(&at("outcome")).unwrap();
            assert_eq!(outcome, Some(Outcome::Ended(Exit::Code(7))));
            assert_eq!(fs::read_to_string(at("out")).unwrap().trim(), "break", "once");
            assert!(!self::processes().signal_session(&id, Signal::Interrupt).unwrap());
        }
    }
}

#[test]
fn an_interrupt_before_the_start_lets_nothing_start() {
    let folder = Desk::new();
    let [processes, _] = launching(folder.path());
    let outcome = folder.path().join("outcome");
    let command = helper(&["wait", "ran", "0"]).directory(folder.path());
    let held = processes.hold_launched(command, &outcome, "").unwrap();
    assert!(processes.signal_session(&held.id(), Signal::Interrupt).unwrap());
    held.release().unwrap().wait();
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Interrupted));
    assert!(!folder.path().join("ran").exists());
}

#[test]
fn what_a_launched_program_leaves_ends_before_its_outcome_is_there() {
    let folder = Desk::new();
    let [processes, _] = launching(folder.path());
    let outcome = folder.path().join("outcome");
    let command = helper(&["leave", "left"]).directory(folder.path());
    let held = processes.hold_launched(command, &outcome, "").unwrap();
    let launched = held.release().unwrap();
    eventually("an outcome", || outcome.exists());
    assert_eq!(named(folder.path(), "left"), None);
    assert!(folder.path().join("left").exists());
    assert_eq!(launched.wait(), Exit::Code(0));
}

/// Its helpers are nothing without it. What else it leaves is wanted, also by its own
/// name.
#[test]
fn only_a_launched_programs_helpers_end_with_it() {
    let folder = Desk::new();
    let [processes, _] = launching(folder.path());
    let outcome = folder.path().join("outcome");
    let own = folder.path().join("acme-provider-net_v1.exe");
    fs::copy(HELPER, &own).unwrap();
    let command = helper(&["leave-two", own.to_str().unwrap()]).directory(folder.path());
    let launched = processes.hold_launched(command, &outcome, "acme-provider-").unwrap();
    assert_eq!(launched.release().unwrap().wait(), Exit::Code(0));
    assert_eq!(named(folder.path(), "one"), None, "its helper has ended");
    let other = written(folder.path(), "two");
    assert_eq!(Outcome::left(&outcome).unwrap(), [other]);
    assert!(other.is_running());
    other.kill_session();
}

/// Not there after a test, however that goes.
struct Both([ProcessId; 2]);

impl Drop for Both {
    fn drop(&mut self) {
        for id in self.0 {
            id.kill();
        }
    }
}

/// Behind one by the same name, as Chocolatey and Scoop put into a folder of programs. An
/// interrupt ends the first alone, and the helpers are of use as long as the program is
/// there.
#[test]
fn a_program_behind_another_by_its_name_is_waited_for() {
    let folder = Desk::new();
    let [processes, _] = launching(folder.path());
    let at = |name: &str| folder.path().join(name);
    let outcome = at("outcome");
    fs::create_dir(at("real")).unwrap();
    let [first, real, provider] = ["acme.exe", r"real\acme.exe", r"real\acme-provider.exe"].map(at);
    for file in [&first, &real, &provider] {
        fs::copy(HELPER, file).unwrap();
    }
    let command = Command::new(first, environment()).arg("shim").arg(real).arg(provider);
    let command = command.arg("go").directory(folder.path());
    let launched = processes.hold_launched(command, &outcome, "acme-provider").unwrap();
    let launched = launched.release().unwrap();
    let both = Both(["ran", "started"].map(|name| written(folder.path(), name)));
    let [program, _] = both.0;
    launched.signal(Signal::Interrupt).unwrap();
    eventually("the program is the one", || Began::read(&outcome).unwrap() == Began::As(program));
    std::thread::sleep(Duration::from_millis(200));
    assert!(program.is_running() && launched.id().is_running());
    assert_eq!(Outcome::read(&outcome).unwrap(), None);
    // From here on it is the one that an interrupt is for, whoever it is that sends it.
    let has_heard = |count: &str| fs::read_to_string(at("heard")).is_ok_and(|it| it == count);
    eventually("the first is heard", || has_heard("1"));
    launched.signal(Signal::Interrupt).unwrap();
    eventually("the second is", || has_heard("2"));
    assert!(self::processes().signal_session(&launched.id(), Signal::Interrupt).unwrap());
    eventually("the next app's is", || has_heard("3"));
    fs::write(at("go"), "").unwrap();
    launched.wait();
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Ended(Exit::Unknown)));
    assert!(!both.0.iter().any(ProcessId::is_running));
}

#[test]
fn a_launched_program_outlives_its_launcher() {
    let folder = Desk::new();
    let [processes, _] = launching(folder.path());
    let outcome = folder.path().join("outcome");
    let command = helper(&["wait", "program", "1000"]).directory(folder.path());
    let launched = processes.hold_launched(command, &outcome, "").unwrap().release().unwrap();
    let program = written(folder.path(), "program");
    eventually("it is written down", || Began::read(&outcome).unwrap() == Began::As(program));
    end_alone(launched.id());
    assert_eq!(launched.wait(), KILLED);
    std::thread::sleep(Duration::from_millis(300));
    assert!(program.is_running());
    assert_eq!(Began::read(&outcome).unwrap(), Began::As(program), "nothing else names it");
    assert_eq!(Outcome::read(&outcome).unwrap(), None);
    program.kill_session();
}

/// As a person does in the Task Manager: not what it started.
#[allow(unsafe_code, reason = "ending one process")]
fn end_alone(id: ProcessId) {
    // SAFETY: the handle is new and closed here, and nothing is asked of it
    // that it wasn't opened for.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, false, id.pid()).unwrap();
        let process = OwnedHandle::from_raw_handle(process.0);
        TerminateProcess(HANDLE(process.as_raw_handle()), 137).unwrap();
    }
}

#[test]
fn a_launched_program_that_cannot_start_is_told_before_or_in_the_outcome() {
    let folder = Desk::new();
    let [processes, _] = launching(folder.path());
    let outcome = folder.path().join("outcome");
    let launch = |command| processes.hold_launched(command, &outcome, "").map(|_| ());
    let missing = launch(Command::new(r"C:\nonexistent\x.exe", environment()));
    assert!(matches!(missing, Err(ProcessError::Start { .. })));
    let raw = launch(helper(&["say"]).raw("two words"));
    assert!(matches!(raw, Err(ProcessError::Refused(_))));
    let nobody = Processes::new(Guard::Nobody).unwrap();
    let nobody = nobody.hold_launched(helper(&["folder"]), &outcome, "").map(|_| ());
    assert!(matches!(nobody, Err(ProcessError::Refused(_))));

    let plain = folder.path().join("plain.exe");
    fs::write(&plain, "").unwrap();
    let command = Command::new(plain, environment());
    processes.hold_launched(command, &outcome, "").unwrap().release().unwrap().wait();
    let outcome = Outcome::read(&outcome).unwrap();
    assert!(matches!(outcome, Some(Outcome::NotStarted(error)) if error != 0), "{outcome:?}");
}

// Services and the runner

#[test]
fn a_service_is_ready_by_a_line_and_one_that_never_comes_says_why() {
    let processes = processes();
    let start = |command, word: &'static str| ServiceStart {
        command,
        ready: Ready::line(move |line| line == word),
        timeout: Duration::from_secs(1),
        removing: Vec::new(),
    };
    let serving = start(helper(&["ready", "serving"]), "serving");
    let serving = Service::start(&processes, serving, &Cancel::new()).unwrap();
    assert!(serving.is_running() && serving.stdout().contains("serving"));
    drop(serving);
    let failed = start(helper(&["say", "", "no such host", "7"]), "serving");
    match Service::start(&processes, failed, &Cancel::new()) {
        Err(ServiceError::Ended { exit, said }) => {
            assert_eq!((exit, said.trim()), (Exit::Code(7), "no such host"));
        }
        other => panic!("{other:?}"),
    }
    let slow = start(helper(&["ready", "waiting"]), "serving");
    let slow = Service::start(&processes, slow, &Cancel::new());
    assert!(matches!(slow, Err(ServiceError::NotReady { .. })), "{slow:?}");
    eventually("nothing is left", || processes.running().is_empty());
}

#[test]
fn a_dropped_run_stops() {
    let folder = Desk::new();
    let runner = Runner::new(&processes(), 2);
    let run = runner.run(Run::new(helper(&["wait", "pid", "1000"]).directory(folder.path())));
    let id = written(folder.path(), "pid");
    drop(run);
    eventually("stopped", || !id.is_running());
}

#[test]
fn a_program_is_found_by_its_name_in_any_case_of_path() {
    let folder = Desk::new();
    let system = environment().get("PATH").unwrap().to_owned();
    let mut path = folder.path().as_os_str().to_owned();
    path.push(";");
    path.push(&system);
    fs::write(folder.path().join("cmd"), "no program's ending").unwrap();
    let environment = Environment::empty().with("Path", path);
    let expected = Path::new(&system).join("cmd.exe");
    for name in ["cmd", "cmd.exe"] {
        assert_eq!(find_program(name, &environment), Some(expected.clone()));
    }
    assert_eq!(find_program("no-such-program", &environment), None);
}

// Terminals

/// Reads until `word` is there to be seen, and gives what is.
#[track_caller]
fn read_until(reader: &mut impl Read, word: &str) -> String {
    let mut said = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        let text = shown(&said);
        if text.contains(word) {
            return text;
        }
        let count = reader.read(&mut buffer).unwrap();
        assert!(count > 0, "ended before {word:?}: {:?}", String::from_utf8_lossy(&said));
        said.extend(&buffer[..count]);
    }
}

/// To the end, on a thread of its own.
fn swallow(mut reader: PtyReader) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut all = Vec::new();
        reader.read_to_end(&mut all).unwrap();
        all
    })
}

#[test]
fn a_shell_has_a_terminal_of_its_own() {
    let processes = processes();
    let command = cmd().args(["/d", "/k", "prompt $$$S"]);
    let pty = processes.open_pty(command, PtySize::cells(30, 100)).unwrap();
    let (mut reader, mut writer) = (pty.reader(), pty.writer());
    read_until(&mut reader, "$ ");
    assert_eq!((pty.foreground(), pty.device()), (Some(pty.id().pid()), Path::new("")));

    let mut say = |text: &str| writer.write_all(text.as_bytes()).unwrap();
    say("mode con\r");
    let said = read_until(&mut reader, "$ ");
    assert!(said.contains("100") && said.contains("30"), "{said}");
    pty.resize(PtySize::cells(40, 120)).unwrap();
    assert_eq!(pty.size().unwrap(), PtySize::cells(40, 120));
    say("mode con\r");
    read_until(&mut reader, "120");

    // Ctrl-C reaches the program in front and not the shell.
    let folder = Desk::new();
    let file = folder.path().join("pid");
    say(&format!("\"{HELPER}\" asked \"{}\" 6\r", file.display()));
    let program = written(folder.path(), "pid");
    assert_eq!(pty.foreground(), Some(program.pid()));
    say("\x03");
    read_until(&mut reader, "interrupt");
    eventually("it ended", || !program.is_running());
    assert_eq!((pty.exit(), pty.foreground()), (None, Some(pty.id().pid())));

    say("exit 9\r");
    // To the end before the exit is waited for, as a terminal reads.
    reader.read_to_end(&mut Vec::new()).unwrap();
    assert_eq!((pty.wait(), pty.foreground()), (Exit::Code(9), None));
}

#[test]
fn what_is_elsewhere_is_not_in_front() {
    let folder = Desk::new();
    let window = windowed(folder.path());
    // It is by its name that a program is a shell.
    let shell = folder.path().join("nu.exe");
    fs::copy(HELPER, &shell).unwrap();
    let processes = processes();
    let command = Command::new(shell, environment()).arg("shell").arg(&window);
    let pty = processes.open_pty(command.directory(folder.path()), PtySize::cells(24, 80)).unwrap();
    let reads = swallow(pty.reader());
    let _windows = ["window", "window-helper"].map(|name| Stays::of(folder.path(), name));
    assert_eq!(written(folder.path(), "shell"), pty.id());
    let front = written(folder.path(), "front");
    assert_eq!(pty.foreground(), Some(front.pid()));
    front.kill_session();
    eventually("it ended", || !front.is_running());
    assert_eq!(pty.foreground(), Some(pty.id().pid()));
    drop(pty);
    reads.join().unwrap();
}

/// Git's `bin\bash.exe`, by the layout of its files: a person sees one shell.
/// Any other shell in a shell is a program like others.
#[test]
fn a_shell_that_only_starts_another_is_not_behind_it() {
    let processes = processes();
    for (inner, is_one) in [(r"usr\bin\bash.exe", true), (r"other\bash.exe", false)] {
        let folder = Desk::new();
        let window = windowed(folder.path());
        let [outer, inner] = [r"bin\bash.exe", inner].map(|name| {
            let program = folder.path().join(name);
            fs::create_dir_all(program.parent().unwrap()).unwrap();
            fs::copy(HELPER, &program).unwrap();
            program
        });
        let command = Command::new(outer, environment()).arg("launcher").arg(inner).arg(&window);
        let command = command.directory(folder.path());
        let pty = processes.open_pty(command, PtySize::cells(24, 80)).unwrap();
        let reads = swallow(pty.reader());
        let _windows = ["window", "window-helper"].map(|name| Stays::of(folder.path(), name));
        let shell = written(folder.path(), "shell");
        assert_ne!(shell, pty.id());
        let front = written(folder.path(), "front");
        assert_eq!(pty.foreground(), Some(front.pid()));
        front.kill_session();
        eventually("it ended", || !front.is_running());
        let expected = if is_one { pty.id() } else { shell };
        assert_eq!(pty.foreground(), Some(expected.pid()));
        drop(pty);
        reads.join().unwrap();
    }
}

#[test]
fn hanging_up_ends_the_shell_what_it_started_and_whoever_waits() {
    let folder = Desk::new();
    let processes = processes();
    let pty = processes
        .open_pty(helper(&["family", "."]).directory(folder.path()), PtySize::cells(24, 80))
        .unwrap();
    written(folder.path(), "family");
    let started = FAMILY.map(|name| written(folder.path(), name));
    let away = written(folder.path(), "away");
    let reads = swallow(pty.reader());
    // A paste that nobody reads.
    let mut writer = pty.writer();
    let writes = std::thread::spawn(move || writer.write_all(&vec![b'x'; 8 << 20]));
    std::thread::sleep(Duration::from_millis(50));
    drop(pty);
    reads.join().unwrap();
    assert!(writes.join().unwrap().is_err());
    for one in &started {
        eventually(&format!("{one} ends"), || !one.is_running());
    }
    eventually("let go of", || processes.running().is_empty());
    assert!(away.is_running());
    away.kill_session();
}

/// This crate's helper as a program made for windows, which is one word of
/// its file.
fn windowed(folder: &Path) -> PathBuf {
    let mut program = fs::read(HELPER).unwrap();
    let header = u32::from_le_bytes(program[0x3C..0x40].try_into().unwrap()) as usize;
    let word = &mut program[header + 0x5C..header + 0x5E];
    assert_eq!(word, [3, 0]);
    word[0] = 2;
    let path = folder.join("windowed.exe");
    fs::write(&path, program).unwrap();
    path
}

/// One that is to be there at the end. Its handle is kept, so that it can be
/// told how it ended if it did. It is ended here, however the test goes:
/// nobody else does it.
struct Stays {
    name: String,
    id: ProcessId,
    process: OwnedHandle,
}

#[allow(unsafe_code, reason = "asking how another's program ended")]
impl Stays {
    #[track_caller]
    fn of(folder: &Path, name: &str) -> Self {
        let id = written(folder, name);
        // SAFETY: the new handle is nobody else's.
        let process = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id.pid()).unwrap();
            OwnedHandle::from_raw_handle(process.0)
        };
        Self { name: name.to_owned(), id, process }
    }

    /// The code it ended with, and after how many milliseconds; `None` while
    /// it runs.
    fn end(&self) -> Option<(u32, u64)> {
        if self.id.is_running() {
            return None;
        }
        let process = HANDLE(self.process.as_raw_handle());
        let mut code = 0;
        let mut times = [FILETIME::default(); 4];
        let [begun, ended, kernel, user] = &mut times;
        // SAFETY: the handle is open, and all of them are there to write to.
        unsafe {
            GetExitCodeProcess(process, &raw mut code).unwrap();
            GetProcessTimes(process, begun, ended, kernel, user).unwrap();
        }
        let [begun, ended, ..] =
            times.map(|time| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime));
        // In steps of 100 ns.
        Some((code, ended.saturating_sub(begun) / 10_000))
    }
}

impl Drop for Stays {
    fn drop(&mut self) {
        self.id.kill_session();
    }
}

/// With how each ended that did: 137 is this crate's doing, any other code
/// somebody else's or its own.
#[track_caller]
fn all_stay(all: &[Stays]) {
    if all.iter().all(|one| one.end().is_none()) {
        return;
    }
    let all = all.iter().map(|one| match one.end() {
        None => format!("{} ({}) runs", one.name, one.id.pid()),
        Some((code, after)) => {
            let (name, pid) = (&one.name, one.id.pid());
            format!("{name} ({pid}) ended with {code} (0x{code:X}), {after} ms after it began")
        }
    });
    panic!("one is gone that is to stay:\n{}", all.collect::<Vec<_>>().join("\n"));
}

#[test]
fn a_window_stays_when_its_terminal_closes_and_when_the_app_quits() {
    for quits in [false, true] {
        let folder = Desk::new();
        let window = windowed(folder.path());
        let processes = processes();
        let command = helper(&["desk", window.to_str().unwrap()]).directory(folder.path());
        let pty = processes.open_pty(command, PtySize::cells(24, 80)).unwrap();
        let reads = swallow(pty.reader());
        let stay = WINDOWS.map(|name| Stays::of(folder.path(), name));
        let ends = ["desk", "helper"].map(|name| written(folder.path(), name));
        let begun = Instant::now();
        if quits {
            processes.shutdown(Duration::from_millis(500));
            // The one without a window has to be killed, and nothing waits
            // for the windows.
            assert!(begun.elapsed() < Duration::from_millis(1500), "{:?}", begun.elapsed());
        } else {
            drop(pty);
        }
        reads.join().unwrap();
        for one in &ends {
            eventually(&format!("{one} ends"), || !one.is_running());
        }
        eventually("let go of", || processes.running().is_empty());
        // The last to know of the job.
        drop(processes);
        std::thread::sleep(Duration::from_millis(200));
        all_stay(&stay);
    }
}

/// With nothing but windows left, quitting waits for nobody.
#[test]
fn quitting_does_not_wait_for_a_window() {
    let folder = Desk::new();
    let window = windowed(folder.path());
    let processes = processes();
    let command = helper(&["open", window.to_str().unwrap(), HELPER]).directory(folder.path());
    let pty = processes.open_pty(command, PtySize::cells(24, 80)).unwrap();
    let reads = swallow(pty.reader());
    let window = Stays::of(folder.path(), "opened");
    pty.wait();
    let begun = Instant::now();
    processes.shutdown(Duration::from_secs(5));
    assert!(begun.elapsed() < Duration::from_secs(1), "{:?}", begun.elapsed());
    reads.join().unwrap();
    drop((pty, processes));
    std::thread::sleep(Duration::from_millis(200));
    all_stay(&[window]);
}

#[test]
fn unread_words_keep_nothing_alive() {
    for quits in [false, true] {
        let processes = processes();
        let pty =
            processes.open_pty(helper(&["forever", "words"]), PtySize::cells(24, 80)).unwrap();
        let shell = pty.id();
        std::thread::sleep(Duration::from_millis(200));
        if quits {
            processes.shutdown(Duration::from_millis(200));
        } else {
            drop(pty);
        }
        eventually("ended", || !shell.is_running());
        eventually("let go of", || processes.running().is_empty());
    }
}

/// What a shell left in its console keeps the terminal, as elsewhere.
#[test]
fn a_terminal_ends_with_the_last_program_in_it() {
    let folder = Desk::new();
    let processes = processes();
    let command = helper(&["leave", "left"]).directory(folder.path());
    let pty = processes.open_pty(command, PtySize::cells(24, 80)).unwrap();
    let reads = swallow(pty.reader());
    assert_eq!(pty.wait_for(Duration::from_secs(10)), Some(Exit::Code(0)));
    let left = written(folder.path(), "left");
    std::thread::sleep(Duration::from_millis(200));
    assert!(left.is_running() && !reads.is_finished());
    left.kill_session();
    assert!(shown(&reads.join().unwrap()).contains("out"));
}

#[test]
fn a_terminal_that_cannot_start_leaves_nothing() {
    let processes = processes();
    let missing = Command::new(r"C:\nonexistent\sh.exe", environment());
    let missing = processes.open_pty(missing, PtySize::cells(24, 80));
    assert!(matches!(missing, Err(ProcessError::Start { .. })), "{missing:?}");
    assert!(processes.running().is_empty());
}

// When the app goes

/// What is in the app's terminal, but the windows opened from it.
const DESK: [&str; 2] = ["desk", "helper"];
const WINDOWS: [&str; 4] = ["window", "window-helper", "opened", "opened-helper"];

/// Not there after a test, however that goes.
struct App(std::process::Child);

impl App {
    /// Answers once it is ready.
    fn start(folder: &Path, how: &str) -> Self {
        windowed(folder);
        let app = std::process::Command::new(HELPER).arg(how).arg(folder).spawn().unwrap();
        let app = Self(app);
        eventually("ready", || folder.join("ready").exists());
        app
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The hosts of the consoles that the system keeps for `app` and its children, but
/// `without`'s. A [`ProcessId::session`] leaves them out.
fn consoles(app: ProcessId, without: &[ProcessId]) -> Vec<ProcessId> {
    let apart: Vec<_> = without.iter().flat_map(ProcessId::session).collect();
    let all: Vec<_> = app.session().into_iter().filter(|id| !apart.contains(id)).collect();
    let is_for_one = |host: &ProcessId| host.parent().is_some_and(|parent| all.contains(&parent));
    let hosts: Vec<_> = hosts().into_iter().filter(is_for_one).collect();
    assert!(!hosts.iter().any(|host| all.contains(host)));
    hosts
}

/// Every host of a console. Its parent is the program that it is for.
#[allow(unsafe_code, reason = "a list of all processes")]
fn hosts() -> Vec<ProcessId> {
    let mut entry =
        PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = Vec::new();
    // SAFETY: the snapshot is new and nobody else's; the entry says its size and is read
    // only when a call has filled it.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
        let _closed = OwnedHandle::from_raw_handle(all.0);
        let mut more = Process32FirstW(all, &raw mut entry);
        while more.is_ok() {
            let name = entry.szExeFile.split(|unit| *unit == 0).next().unwrap_or_default();
            if String::from_utf16_lossy(name).eq_ignore_ascii_case("conhost.exe") {
                found.extend(ProcessId::of(entry.th32ProcessID));
            }
            more = Process32NextW(all, &raw mut entry);
        }
    }
    found
}

#[test]
fn a_killed_app_leaves_nothing_but_the_detached() {
    let folder = Desk::new();
    let mut app = App::start(folder.path(), "app");
    // A window too: nobody is left to tell it from the others.
    let ends = FAMILY.iter().chain(&DESK).chain(&WINDOWS).chain(&["held"]);
    let mut ends: Vec<_> = ends.map(|name| named(folder.path(), name).expect(name)).collect();
    let stays = ["away", "detached"].map(|name| named(folder.path(), name).expect(name));
    let consoles = consoles(ProcessId::of(app.0.id()).unwrap(), &stays);
    assert!(!consoles.is_empty());
    ends.extend(consoles);
    app.0.kill().unwrap();
    app.0.wait().unwrap();
    for one in ends {
        eventually(&format!("{one} ends"), || !one.is_running());
    }
    std::thread::sleep(Duration::from_millis(300));
    for one in stays {
        assert!(one.is_running());
        one.kill_session();
    }
    assert!(!folder.path().join("held-ran").exists(), "what was held never ran");
}

#[test]
fn a_quitting_app_leaves_nothing_but_the_detached_and_windows() {
    let folder = Desk::new();
    let mut app = App::start(folder.path(), "quitting-app");
    let stay = ["away", "detached"].iter().chain(&WINDOWS);
    let stay: Vec<_> = stay.map(|name| Stays::of(folder.path(), name)).collect();
    fs::write(folder.path().join("quit"), "").unwrap();
    assert!(app.0.wait().unwrap().success());
    for name in FAMILY.iter().chain(&DESK).chain(&["held"]) {
        eventually(name, || named(folder.path(), name).is_none());
    }
    all_stay(&stay);
    assert!(!folder.path().join("held-ran").exists());
}

/// Whatever it was doing when it was killed.
#[test]
fn an_app_killed_while_it_starts_children_leaves_none() {
    for round in 0..20_u64 {
        let folder = Desk::new();
        let mut app = std::process::Command::new(HELPER)
            .arg("storm")
            .arg(folder.path())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut begun = String::new();
        std::io::BufReader::new(app.stdout.take().unwrap()).read_line(&mut begun).unwrap();
        assert_eq!(begun.trim(), "begun");
        std::thread::sleep(Duration::from_micros(round * 1700));
        let started = ProcessId::of(app.id()).unwrap().session();
        app.kill().unwrap();
        app.wait().unwrap();
        eventually("those that were there ended", || !started.iter().any(ProcessId::is_running));
        // And those that were just starting.
        std::thread::sleep(Duration::from_millis(100));
        for file in fs::read_dir(folder.path()).unwrap() {
            let name = file.unwrap().file_name();
            assert!(named(folder.path(), name.to_str().unwrap()).is_none(), "{name:?}");
        }
    }
}

// Folders

/// The home of an isolated run is a child's too.
#[test]
fn an_isolated_child_has_its_own_home() {
    use overterm_platform::{App, Folder, Platform};
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let home = platform.folders().path(Folder::Home);
    let command =
        Command::new(find_program("cmd", &platform.environment()).unwrap(), platform.environment());
    let done = run(Run::new(command.raw(r#"/d /c "echo %USERPROFILE%& echo %KUBECONFIG%""#)));
    assert_eq!(text(&done.stdout), format!("{}\r\n%KUBECONFIG%", home.display()));
    let support = platform.folders().make(Folder::Support).unwrap();
    fs::write(support.join("file"), "x").unwrap();
    assert!(platform.trash().put(&support.join("file")).unwrap().exists());
}
