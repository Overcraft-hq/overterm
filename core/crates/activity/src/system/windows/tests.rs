//! What only Windows says, on Windows itself.

use std::fmt::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::process::Command as Program;
use std::sync::Arc;

use super::Windows;
use super::calls::{self, Rights};
use super::files;
use crate::command::Command;
use crate::made::Bullets;
use crate::process::{Id, Process, User};
use crate::signal::{Aim, Answer, Priority, Refusal, Signal};
use crate::signals::{Signals, Started};
use crate::sockets::Protocol;
use crate::system::child::{Own, eventually};
use crate::system::{Holds, System, Wants};

fn waits() -> Program {
    let mut program = Program::new("cmd.exe");
    program.args(["/d", "/q", "/c", "echo ready& set /p line="]);
    program
}

const EVERY: Wants = Wants { command: true, markers: true, terraform: true };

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
    let mut waits = waits();
    waits.env("OVERTERM_TAB_ID", "pane-7").env("OVERTERM_MCP_TOKEN", "s3cret");
    let mut child = Own::start(waits.env("TF_WORKSPACE", "live").env("TF_TOKEN_acme", "s3cret"));
    child.says(5);
    let process = child.process(&windows);
    assert_eq!(process.parent, std::process::id());
    let read = windows.arguments(process.id, EVERY);
    let command = Command::masked(read.command.unwrap(), None, &Bullets);
    assert!(command.text().ends_with("echo ready& set /p line="), "{}", command.text());
    assert_eq!(read.markers.unwrap().tab.as_deref(), Some("pane-7"));
    assert_eq!(read.terraform.unwrap().workspace.as_deref(), Some("live"));
    let path = windows.identity(process.id).path.unwrap().to_lowercase();
    assert!(path.ends_with(r"\cmd.exe"), "{path}");
}

const GIT: &str = r"C:\Program Files\Git\";

/// What Git's shell does with `words`, in a pane of the name `tab`. `None` if
/// there is no Git here.
fn in_gits_shell(tab: &str, words: &str) -> Option<()> {
    let bash = Path::new(GIT).join(r"bin\bash.exe");
    if !bash.exists() {
        eprintln!("not checked: there is no Git here");
        return None;
    }
    let mut shell = Program::new(bash);
    let ended = shell.args(["-c", words]).env("OVERTERM_TAB_ID", tab).status().unwrap();
    assert!(ended.success(), "{ended}");
    Some(())
}

fn begun(windows: &Windows, since: u64) -> Vec<Process> {
    let all = windows.processes().unwrap().into_iter().map(|listed| listed.process);
    all.filter(|process| process.id.start >= since && !process.is_zombie()).collect()
}

/// For a failure's message: of each program begun since that is Git's, is
/// called `name`, or won't say where its file is, whose child it is and what
/// can be known of its environment. The names in that, and never a value.
fn told(windows: &Windows, since: u64, name: &str) -> String {
    let mut told = String::from("begun since:");
    let all = windows.processes().unwrap();
    for process in begun(windows, since) {
        let path = windows.identity(process.id).path;
        let is_gits = path.as_ref().is_none_or(|path| path.starts_with(GIT));
        if !is_gits && !process.short_name.eq_ignore_ascii_case(name) {
            continue;
        }
        let parent = all.iter().find(|listed| listed.process.pid() == process.parent);
        let parent = parent.map_or("gone", |listed| &listed.process.short_name);
        let environment = calls::open(process.pid(), Rights::Read)
            .and_then(|process| calls::environment(&process))
            .map(|environment| {
                let entries =
                    environment.split(|unit| *unit == 0).filter(|entry| !entry.is_empty());
                // Windows has names of its own that begin with the sign.
                let end = |entry: &[u16]| entry.iter().skip(1).position(|unit| *unit == 61);
                let names = entries.map(|entry| match end(entry) {
                    Some(end) => String::from_utf16_lossy(&entry[..=end]),
                    None => "(no name)".to_owned(),
                });
                (environment.len(), names.collect::<Vec<_>>())
            });
        let (pid, name) = (process.pid(), &process.short_name);
        let file = path.as_deref().unwrap_or("a file not known");
        write!(told, "\n{pid} {name}, {file}, child of {} ({parent}): ", process.parent).unwrap();
        write!(told, "{environment:?}").unwrap();
    }
    told
}

/// Ends one of the test's own.
fn end(windows: &Windows, id: Id) {
    let signals = signals();
    signals.own(id);
    let aim = Aim::new(id, windows.identity(id).path);
    let answer = signals.send(Signal::Kill, &aim);
    assert!(matches!(answer, Answer::Sent { .. } | Answer::Ended { .. }), "{answer:?}");
}

/// Git's shell starts it outside of the terminal's job, and through a process
/// that is gone by then.
#[test]
fn a_windows_program_that_gits_shell_left_has_its_mark() {
    let windows = Windows::new();
    let since = windows.now().clock;
    let tag = format!("test-{}", std::process::id());
    let words = "ping -n 60 127.0.0.1 >/dev/null 2>&1 & exit 0";
    if in_gits_shell(&tag, words).is_none() {
        return;
    }
    // It is the test's own, by a mark that nobody else has.
    let left = || {
        let mut all = begun(&windows, since).into_iter();
        all.find(|process| {
            let wants = Wants { markers: true, ..Wants::default() };
            process.short_name.eq_ignore_ascii_case("ping.exe")
                && process.is_own(User::ME)
                && windows
                    .arguments(process.id, wants)
                    .markers
                    .is_some_and(|markers| markers.tab.as_deref() == Some(&*tag))
        })
    };
    assert!(eventually(|| left().is_some()), "{}", told(&windows, since, "ping.exe"));
    end(&windows, left().unwrap().id);
    assert!(eventually(|| left().is_none()));
}

/// One of its own it tells the environment in another way than Windows': where
/// it was started can't be known, and that is what is said.
#[test]
fn what_gits_shell_left_of_its_own_kind_doesnt_say_whose_it_is() {
    let windows = Windows::new();
    let since = windows.now().clock;
    // A time that nobody else waits: by it the test knows its own.
    let time = format!("60.{}", std::process::id());
    let words = format!("sleep {time} >/dev/null 2>&1 & exit 0");
    if in_gits_shell("test", &words).is_none() {
        return;
    }
    let left = || {
        let mut all = begun(&windows, since).into_iter();
        all.find(|process| {
            let wants = Wants { command: true, ..Wants::default() };
            let command = windows.arguments(process.id, wants).command;
            let command = command.map(|command| Command::masked(command, None, &Bullets));
            process.short_name.eq_ignore_ascii_case("sleep.exe")
                && command.is_some_and(|command| command.text().ends_with(&time))
        })
    };
    let told = || told(&windows, since, "sleep.exe");
    assert!(eventually(|| left().is_some()), "{}", told());
    let process = left().unwrap();
    assert!(process.is_own(User::ME));
    assert_eq!(windows.arguments(process.id, EVERY).markers, None, "{}", told());
    end(&windows, process.id);
    assert!(eventually(|| left().is_none()));
}

/// Whether it has `path` open, or something in it.
fn has_open(windows: &Windows, id: Id, path: &Path) -> bool {
    let path = path.to_str().unwrap().to_lowercase();
    let open = windows.open(id, false).unwrap();
    let files = open.iter().filter(|it| it.holds == Holds::File);
    let mut paths = files.filter_map(|it| windows.open_path(id, it.number));
    paths.any(|it| it.to_lowercase().starts_with(&path))
}

#[test]
fn what_a_process_has_open_is_told_with_where_it_works() {
    let windows = Windows::new();
    let folder = tempfile::tempdir().unwrap();
    let real = std::fs::canonicalize(folder.path()).unwrap();
    let real = Path::new(real.to_str().unwrap().trim_start_matches(r"\\?\"));
    let me = windows.process(std::process::id()).unwrap().id;
    let file = std::fs::File::create(real.join("open.txt")).unwrap();
    assert!(has_open(&windows, me, &real.join("open.txt")));
    drop(file);
    assert!(!has_open(&windows, me, real));

    // One that waits at a pipe, for which nobody waits for long.
    let works = real.join("works");
    std::fs::create_dir(&works).unwrap();
    let mut child = Own::start(waits().current_dir(&works));
    child.says(5);
    let id = child.process(&windows).id;
    let begun = std::time::Instant::now();
    assert!(has_open(&windows, id, &works));
    assert!(!has_open(&windows, id, &real.join("other")));
    let (took, waiting) = (begun.elapsed(), files::waiting());
    eprintln!("both took {took:?}, {waiting} threads wait");
    assert!(took.as_secs() < 5, "{took:?}");
    // Nor can it be moved while somebody works there.
    assert!(std::fs::rename(&works, real.join("moved")).is_err());
    drop(child);
    assert!(eventually(|| std::fs::rename(&works, real.join("moved")).is_ok()));
    assert!(windows.open(id, false).is_none());
}

/// To be run by hand: how all of this user's processes answer.
#[test]
#[ignore = "it looks at everything that runs"]
fn everything_that_runs_says_what_it_has_open() {
    let windows = Windows::new();
    let begun = std::time::Instant::now();
    let (mut silent, mut processes, mut all, mut placed) = (Vec::new(), 0, 0, 0);
    for listed in windows.processes().unwrap() {
        let process = listed.process;
        if !process.is_own(User::ME) || process.is_zombie() {
            continue;
        }
        processes += 1;
        let Some(open) = windows.open(process.id, false) else {
            silent.push(process.short_name.clone());
            continue;
        };
        let files = open.iter().filter(|it| it.holds == Holds::File);
        for file in files {
            all += 1;
            placed += usize::from(windows.open_path(process.id, file.number).is_some());
        }
    }
    let waiting = files::waiting();
    println!(
        "{processes} processes, {all} files, {placed} with a path, silent {silent:?}, {waiting} \
         threads wait, {:?}",
        begun.elapsed()
    );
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
    // Each call by itself first: it says which failed, and how.
    calls::cores().unwrap();
    calls::memory().unwrap();
    calls::system(calls::PAGE_FILES).unwrap();
    calls::network().unwrap();
    let windows: Arc<dyn System> = Arc::new(Windows::new());
    let counters = windows.counters().unwrap();
    // Those of this group at least.
    let cores = std::thread::available_parallelism().unwrap().get();
    assert!(counters.cores.len() >= cores, "{:?}", counters.cores);
    assert!(counters.cores.iter().all(|core| core.all > 0), "{:?}", counters.cores);
    assert!(counters.memory > 1 << 30 && counters.app > 0 && counters.app < counters.memory);
    assert!(counters.swap_used <= counters.swap, "{counters:?}");
    assert!(counters.up.unwrap().as_secs() > 0 && counters.network.is_some());
    assert!(windows.user_name(User::ME).is_some_and(|name| !name.is_empty()));
}
