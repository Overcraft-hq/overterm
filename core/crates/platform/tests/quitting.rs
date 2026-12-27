//! What becomes of a run that is let go when the app quits. Its program is one
//! that hears an interrupt and takes its time, as Terraform does.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use overterm_platform::process::warden::Guard;
use overterm_platform::process::{
    Cancel, Command, Environment, Exit, Finished, ProcessId, Processes, Run, Signal, Stopped,
};

const HELPER: &str = env!("CARGO_BIN_EXE_overterm-platform-helper");

#[track_caller]
fn eventually(what: &str, is_it: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_it() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A folder with a plan in it, whose program ends once it is told that it may.
struct Desk {
    folder: tempfile::TempDir,
    /// The app's own program, which reads on: under a name of this desk's.
    app: PathBuf,
}

impl Desk {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let app = folder.path().join("the-app.exe");
        #[cfg(unix)]
        std::os::unix::fs::symlink(HELPER, &app).unwrap();
        #[cfg(windows)]
        fs::copy(HELPER, &app).unwrap();
        Self { folder, app }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn processes(&self) -> Processes {
        Processes::new(Guard::Program(self.app.clone())).unwrap()
    }

    /// Starts the plan on a thread, and waits until it runs.
    fn plan(&self, processes: &Processes, stop: &Cancel) -> (ProcessId, JoinHandle<Finished>) {
        // Windows starts little without it.
        let environment: Environment =
            std::env::vars_os().filter(|(name, _)| name == "SystemRoot").collect();
        let command = Command::new(HELPER, environment).arg("plan").directory(self.folder.path());
        let run = Run::new(command)
            .stopped_by(Signal::Interrupt, Duration::from_secs(100))
            .let_go_when_quitting();
        let (processes, stop) = (processes.clone(), stop.clone());
        let ended = std::thread::spawn(move || processes.run(run, &stop).unwrap());
        (self.id(), ended)
    }

    #[track_caller]
    fn id(&self) -> ProcessId {
        let read = || ProcessId::of(fs::read_to_string(self.path("plan")).ok()?.parse().ok()?);
        eventually("the plan runs", || read().is_some());
        read().unwrap()
    }

    #[track_caller]
    fn is_asked(&self) {
        eventually("it was asked", || self.path("asked").exists());
    }

    /// Lets the program end, and says how often it had been asked to. It has
    /// said more than two pipes hold by then.
    #[track_caller]
    fn done(&self, plan: ProcessId) -> String {
        fs::write(self.path("go"), "").unwrap();
        eventually("the plan ends", || !plan.is_running());
        fs::read_to_string(self.path("done")).expect("it came to its end")
    }

    /// Whether there is somebody who reads on.
    fn is_read_on(&self) -> bool {
        is_running_beside(&self.app)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // One that a test leaves ends, too, and before its folder goes.
        let _ = fs::write(self.path("go"), "");
        let pid = fs::read_to_string(self.path("plan")).ok().and_then(|pid| pid.parse().ok());
        let plan = pid.and_then(ProcessId::of);
        for _ in 0..500 {
            if plan.is_none_or(|plan| !plan.is_running()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(unix)]
fn is_running_beside(app: &Path) -> bool {
    let list = std::process::Command::new("/bin/ps").args(["-axww", "-o", "args="]).output();
    let list = String::from_utf8_lossy(&list.unwrap().stdout).into_owned();
    let line = format!("{} --overterm-read-on", app.display());
    list.lines().any(|args| args.trim_end().ends_with(&line))
}

/// Nobody deletes a program that runs.
#[cfg(windows)]
fn is_running_beside(app: &Path) -> bool {
    app.exists() && fs::remove_file(app).is_err()
}

#[test]
fn it_ends_in_its_own_time_and_somebody_reads_what_it_says() {
    let desk = Desk::new();
    let processes = desk.processes();
    let (plan, ended) = desk.plan(&processes, &Cancel::new());
    processes.shutdown(Duration::from_millis(500));
    let ended = ended.join().unwrap();
    assert_eq!((ended.exit, ended.stopped), (Exit::Unknown, Some(Stopped::LetGo)));
    assert_eq!(String::from_utf8_lossy(&ended.stdout).trim_end(), "planning");
    assert!(processes.running().is_empty());
    // And with this the warden, who ends whatever it still knows of.
    drop(processes);
    assert!(plan.is_running() && desk.is_read_on());
    assert_eq!(desk.done(plan), "1");
    eventually("nobody reads any more", || !desk.is_read_on());
}

#[test]
fn it_stays_when_the_app_is_gone() {
    let desk = Desk::new();
    let app = std::process::Command::new(HELPER).arg("quit").arg(desk.folder.path()).output();
    let app = app.unwrap();
    let said = String::from_utf8_lossy(&app.stdout);
    assert_eq!(said.trim_end(), "Some(LetGo)", "{}", String::from_utf8_lossy(&app.stderr));
    let plan = desk.id();
    std::thread::sleep(Duration::from_millis(300));
    assert!(plan.is_running());
    assert_eq!(desk.done(plan), "1", "the person had asked it already");
}

/// At a second interrupt Terraform gives up without giving its lock back.
#[test]
fn it_is_asked_once_when_it_is_stopped_while_the_app_quits() {
    let desk = Desk::new();
    let (processes, stop) = (desk.processes(), Cancel::new());
    let (plan, ended) = desk.plan(&processes, &stop);
    let quitting = {
        let processes = processes.clone();
        std::thread::spawn(move || processes.shutdown(Duration::from_secs(2)))
    };
    desk.is_asked();
    stop.cancel();
    quitting.join().unwrap();
    assert_eq!(ended.join().unwrap().stopped, Some(Stopped::LetGo));
    assert_eq!(desk.done(plan), "1");
}

#[test]
fn one_that_ends_in_time_ended_as_any_other() {
    let desk = Desk::new();
    let processes = desk.processes();
    let (plan, ended) = desk.plan(&processes, &Cancel::new());
    let quitting = {
        let processes = processes.clone();
        std::thread::spawn(move || processes.shutdown(Duration::from_secs(60)))
    };
    desk.is_asked();
    assert_eq!(desk.done(plan), "1");
    quitting.join().unwrap();
    let ended = ended.join().unwrap();
    assert_eq!((ended.exit, ended.stopped), (Exit::Code(0), Some(Stopped::Quit)));
    assert_eq!(ended.stdout.split(|byte| *byte == b'\n').count(), 4002);
    assert!(!desk.is_read_on());
}

/// The tests of other crates have nobody. On Windows it isn't even asked then.
#[test]
fn it_is_let_go_with_nobody_to_read_on_too() {
    let desk = Desk::new();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let (plan, ended) = desk.plan(&processes, &Cancel::new());
    processes.shutdown(Duration::from_millis(200));
    assert_eq!(ended.join().unwrap().stopped, Some(Stopped::LetGo));
    assert!(plan.is_running() && !desk.is_read_on());
}
