//! A file taken by the app and read by programs.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use overterm_platform::process::warden::Guard;
use overterm_platform::process::{
    Cancel, Command, Environment, Exit, Outcome, ProcessId, Processes, Run,
};
use overterm_platform::sealed::Sealed;

const HELPER: &str = env!("CARGO_BIN_EXE_overterm-platform-helper");
const PLAN: &str = "what was shown";

#[track_caller]
fn eventually(what: &str, is_it: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !is_it() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn environment() -> Environment {
    // Windows starts little without it.
    std::env::var_os("SystemRoot")
        .map_or_else(Environment::empty, |root| Environment::empty().with("SystemRoot", root))
}

fn written(folder: &Path) -> PathBuf {
    let path = folder.join("plan");
    fs::write(&path, PLAN).unwrap();
    path
}

fn names(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).unwrap();
    names.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
}

/// On macOS all of them read at the file's one place.
#[test]
fn each_run_reads_all_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let run = folder.path().join("run");
    fs::create_dir(&run).unwrap();
    let sealed = Sealed::take(&written(folder.path())).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    for _ in 0..3 {
        let lent = sealed.lend(&run).unwrap();
        let command =
            Command::new(HELPER, environment()).arg("read").arg(lent.name()).reading(lent);
        let done = processes.run(Run::new(command), &Cancel::new()).unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert_eq!(
            (done.exit, &*String::from_utf8_lossy(&done.stdout)),
            (Exit::Code(0), PLAN),
            "{said}"
        );
        assert_eq!(names(&run), [""; 0], "nothing is left of it");
    }
}

#[test]
fn an_app_that_is_killed_leaves_nothing_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = written(folder.path());
    let mut app = std::process::Command::new(HELPER)
        .arg("seal")
        .arg(&path)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    BufReader::new(app.stdout.take().unwrap()).read_line(&mut said).unwrap();
    assert_eq!(said.trim(), "sealed");
    assert!(File::open(&path).is_err());
    app.kill().unwrap();
    app.wait().unwrap();
    eventually("gone", || names(folder.path()).is_empty());
}

/// As an apply does, whose app is closed or crashes.
#[test]
fn what_was_launched_reads_it_without_the_app() {
    let folder = tempfile::tempdir().unwrap();
    written(folder.path());
    let mut app = std::process::Command::new(HELPER)
        .arg("launch")
        .arg(folder.path())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut id = String::new();
    BufReader::new(app.stdout.take().unwrap()).read_line(&mut id).unwrap();
    let launcher: ProcessId = id.trim().parse().unwrap();
    app.kill().unwrap();
    app.wait().unwrap();
    let outcome = folder.path().join("outcome");
    assert_eq!(Outcome::read(&outcome).unwrap(), None);
    assert!(launcher.is_running());
    fs::write(folder.path().join("go"), "").unwrap();
    eventually("it ends", || !launcher.is_running());
    let said = fs::read_to_string(folder.path().join("err")).unwrap();
    assert_eq!(Outcome::read(&outcome).unwrap(), Some(Outcome::Ended(Exit::Code(0))), "{said}");
    assert_eq!(fs::read_to_string(folder.path().join("out")).unwrap(), PLAN);
    let mut left = names(folder.path());
    left.sort();
    assert_eq!(left, ["err", "go", "out", "outcome"], "and no copy of it");
}

#[cfg(windows)]
mod windows {
    use overterm_platform::process::ProcessError;

    use super::*;

    #[test]
    fn a_copy_is_nobodys_to_change() {
        let folder = tempfile::tempdir().unwrap();
        let sealed = Sealed::take(&written(folder.path())).unwrap();
        let lent = sealed.lend(folder.path()).unwrap();
        let copy = PathBuf::from(lent.name());
        assert!(fs::write(&copy, "another").is_err());
        assert!(fs::remove_file(&copy).is_err());
        assert!(fs::rename(&copy, folder.path().join("elsewhere")).is_err());
        assert_eq!(fs::read_to_string(&copy).unwrap(), PLAN);
        drop(lent);
        assert!(!copy.exists());
    }

    #[test]
    fn a_copy_is_not_left_to_a_run_that_may_be_let_go() {
        let folder = tempfile::tempdir().unwrap();
        let sealed = Sealed::take(&written(folder.path())).unwrap();
        let run_folder = folder.path().join("run");
        fs::create_dir(&run_folder).unwrap();
        let lent = sealed.lend(&run_folder).unwrap();
        let command = Command::new(HELPER, environment()).arg("read").arg(lent.name());
        let run = Run::new(command.reading(lent)).let_go_when_quitting();
        let refused = Processes::new(Guard::Nobody).unwrap().run(run, &Cancel::new());
        assert!(matches!(refused, Err(ProcessError::Refused(_))));
        assert_eq!(names(&run_folder), [""; 0]);
    }

    /// A program that reads a file by its path relies on it: nobody can put
    /// another folder in the place of one above it while the file is open.
    /// Asked in both ways there are, the newer one the standard library's.
    #[test]
    fn no_folder_above_an_open_file_can_be_renamed() {
        let desk = tempfile::tempdir().unwrap();
        let (above, elsewhere) = (desk.path().join("above"), desk.path().join("elsewhere"));
        let folder = above.join("folder");
        fs::create_dir_all(&folder).unwrap();
        let moves = |what: &Path| {
            let moved = std::process::Command::new("cmd")
                .args(["/d", "/c", "move"])
                .args([what, &elsewhere])
                .output()
                .unwrap();
            moved.status.success()
        };
        // Opened such that it may be renamed and deleted itself.
        let open = File::create(folder.join("file")).unwrap();
        for what in [&above, &folder] {
            let renamed = fs::rename(what, &elsewhere);
            assert!(renamed.is_err() && !moves(what), "{what:?}: {renamed:?}");
        }
        drop(open);
        let sealed = Sealed::take(&written(&folder)).unwrap();
        assert!(fs::rename(&above, &elsewhere).is_err() && !moves(&above), "the app's own");
        let lent = sealed.lend(&folder).unwrap();
        drop(sealed);
        assert!(fs::rename(&above, &elsewhere).is_err() && !moves(&above), "a program's copy");
        drop(lent);
        // Once nothing is open, both work.
        eventually("renamed", || fs::rename(&above, &elsewhere).is_ok());
        eventually("and back", || fs::rename(&elsewhere, &above).is_ok());
        eventually("moved", || moves(&above));
    }
}
