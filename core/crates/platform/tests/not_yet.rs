//! What isn't there yet says so.
#![cfg(windows)]

use std::path::Path;

use overterm_platform::process::warden::Guard;
use overterm_platform::process::{
    Cancel, Command, Environment, ProcessError, Processes, PtySize, Run,
};
use overterm_platform::trash::TrashError;
use overterm_platform::watch::{Detail, Watch, WatchError, Watcher};
use overterm_platform::{App, Folder, Platform};

#[test]
fn processes_terminals_and_watching_answer_not_yet() {
    let processes = Processes::new(Guard::ThisProgram).unwrap();
    let command = || Command::new(r"C:\Windows\System32\cmd.exe", Environment::inherited());
    assert!(matches!(processes.spawn(command()), Err(ProcessError::NotYet(_))));
    assert!(matches!(
        processes.run(Run::new(command()), &Cancel::new()),
        Err(ProcessError::NotYet(_))
    ));
    assert!(matches!(
        processes.open_pty(command(), PtySize::cells(24, 80)),
        Err(ProcessError::NotYet(_))
    ));
    assert!(matches!(processes.hold_detached(command()), Err(ProcessError::NotYet(_))));
    let watcher = Watcher::start(Watch::new(std::env::temp_dir(), Detail::Files), |_| {});
    assert!(matches!(watcher, Err(WatchError::NotYet)));
}

/// Folders are paths only, and they are there already.
#[test]
fn folders_and_an_isolated_run_work() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let support = platform.folders().make(Folder::Support).unwrap();
    std::fs::write(support.join("file"), "x").unwrap();
    let landed = platform.trash().put(&support.join("file")).unwrap();
    assert!(landed.exists());
    let nothing = platform.trash().put(Path::new(r"C:\nonexistent\x"));
    assert!(matches!(nothing, Err(TrashError::NotThere(_))));
}
