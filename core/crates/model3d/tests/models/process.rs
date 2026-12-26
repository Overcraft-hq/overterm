//! Files read by the process, and what it is kept from.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use overterm_model3d::process::{Bounds, Reader};
use overterm_model3d::{Cancel, Kind, Limits, NoSiblings};
#[cfg(windows)]
use overterm_platform::process::Exit;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Command, Confined, Environment, Processes, Run};

use crate::{fixtures, on_disk};

const PROGRAM: &str = env!("CARGO_BIN_EXE_overterm-model");

fn processes() -> Processes {
    Processes::new(Guard::Nobody).unwrap()
}

/// Windows closes a program off only with a container's profile in the registry
/// of whoever runs this, for as long as the program runs. So what starts the
/// reader runs there only where somebody has said that it may.
fn can_be_closed_off() -> Option<Closing> {
    if cfg!(windows) && std::env::var_os("OVERTERM_CONFINED_TESTS").is_none() {
        eprintln!("skipped: OVERTERM_CONFINED_TESTS isn't set");
        return None;
    }
    CLOSING.fetch_add(1, Ordering::SeqCst);
    Some(Closing)
}

/// How many tests may have a reader now.
static CLOSING: AtomicUsize = AtomicUsize::new(0);

/// The last one waits until nothing is left of the profile, for it goes a
/// moment after the last reader, and with this process nobody would do it.
struct Closing;

impl Drop for Closing {
    fn drop(&mut self) {
        let is_last = CLOSING.fetch_sub(1, Ordering::SeqCst) == 1;
        let Some(folder) = std::env::var_os("LOCALAPPDATA").filter(|_| is_last) else { return };
        let folder = Path::new(&folder).join("Packages").join("overterm.confined.isolated");
        let deadline = Instant::now() + Duration::from_secs(10);
        while folder.exists() && CLOSING.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn reader() -> Reader {
    Reader::new(processes(), PROGRAM)
}

/// Another program in the reader's place.
#[cfg(unix)]
fn stand_in(folder: &Path, script: &str) -> Reader {
    use std::os::unix::fs::PermissionsExt;
    let program = folder.join("stand-in");
    std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Reader::new(processes(), program)
}

fn stl(folder: &Path, triangles: usize) -> PathBuf {
    let file = folder.join("ring.stl");
    std::fs::write(&file, fixtures::large_stl(triangles)).unwrap();
    file
}

#[test]
fn the_process_gives_what_the_crate_does() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    for file in fixtures::write(folder.path()) {
        let there = reader().file(&file, &Cancel::new());
        assert!(there == on_disk(&file), "{}", file.display());
    }
    let ring = stl(folder.path(), 100_000);
    assert!(reader().file(&ring, &Cancel::new()) == on_disk(&ring));
}

#[test]
fn what_isnt_there_to_read_is_a_sentence() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    for file in [folder.path().join("missing.stl"), folder.path().to_path_buf()] {
        let error = reader().file(&file, &Cancel::new()).unwrap_err();
        assert_eq!((error.kind, &*error.sentence), (Kind::Reader, "The file can't be read."));
    }
    let file = stl(folder.path(), 12);
    let none = Reader::new(processes(), folder.path().join("nothing"));
    let error = none.file(&file, &Cancel::new()).unwrap_err();
    assert_eq!(error.sentence, "This build of Overterm has no 3D reader.");
    let limits = Limits { file_bytes: 100, ..Limits::default() };
    let small = reader().limits(limits.clone());
    let error = small.file(&file, &Cancel::new()).unwrap_err();
    assert_eq!(error.sentence, "Too large to show here: STL files over 100 bytes aren't read.");
    // Not known by its name, and longer than any may be.
    let bytes = std::fs::read(&file).unwrap();
    let small = reader().limits(Limits { cad_bytes: 100, ..limits });
    let error = small.read("a", &mut &*bytes, &NoSiblings, &Cancel::new()).unwrap_err();
    assert_eq!(error.kind, Kind::TooLarge, "{error}");
}

/// A file that comes to nothing and never ends.
struct Endless;

impl Read for Endless {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        bytes.fill(b' ');
        Ok(bytes.len())
    }
}

#[test]
fn a_file_without_an_end_is_refused() {
    let Some(_closing) = can_be_closed_off() else { return };
    let limits = Limits { file_bytes: 1 << 20, cad_bytes: 1 << 20, ..Limits::default() };
    let small = reader().limits(limits);
    let error = small.read("a.stl", &mut Endless, &NoSiblings, &Cancel::new()).unwrap_err();
    assert_eq!(
        (error.kind, &*error.sentence),
        (Kind::TooLarge, "This file grew while it was read.")
    );
}

#[test]
fn memory_past_the_limit_ends_the_process_with_a_sentence() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    let file = stl(folder.path(), 200_000);
    let bounds = Bounds { memory: 20 << 20, ..Bounds::default() };
    let small = reader().bounds(bounds);
    let error = small.file(&file, &Cancel::new()).unwrap_err();
    assert_eq!(
        (error.kind, &*error.sentence),
        (Kind::TooLarge, "This file needs more than 20 MB of memory to show, so it wasn't read.")
    );
}

/// In a debug build, where so many triangles take several seconds. Not on
/// Windows, which looks every ten: there it takes ten times as many.
#[cfg(all(debug_assertions, unix))]
#[test]
fn processor_time_past_the_limit_ends_the_process() {
    let folder = tempfile::tempdir().unwrap();
    let file = stl(folder.path(), 1_000_000);
    let bounds = Bounds { processor: Duration::from_secs(1), ..Bounds::default() };
    let read = reader().bounds(bounds).file(&file, &Cancel::new());
    let error = read.map(|model| model.triangles()).unwrap_err();
    assert_eq!(
        (error.kind, &*error.sentence),
        (Kind::Stopped, "Reading this file took too long, so it was stopped.")
    );
}

#[test]
fn a_reader_that_is_late_or_not_wanted_is_ended() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    let file = stl(folder.path(), 100_000);
    let bounds = Bounds { time: Duration::ZERO, ..Bounds::default() };
    let hurried = reader().bounds(bounds);
    let error = hurried.file(&file, &Cancel::new()).unwrap_err();
    assert_eq!(error.sentence, "Reading this file took more than 0 seconds, so it was stopped.");

    let cancel = Cancel::new();
    let started = Instant::now();
    std::thread::scope(|scope| {
        let reading =
            scope.spawn(|| reader().read("a.stl", &mut Endless, &NoSiblings, &cancel).unwrap_err());
        std::thread::sleep(Duration::from_millis(100));
        cancel.cancel();
        assert_eq!(reading.join().unwrap().kind, Kind::Stopped);
    });
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(reader().file(&file, &cancel).unwrap_err().kind, Kind::Stopped);
}

#[cfg(unix)]
#[test]
fn a_reader_that_fails_is_a_sentence() {
    let folder = tempfile::tempdir().unwrap();
    let file = stl(folder.path(), 12);
    let read = |script: &str, bounds: Bounds| {
        let reader = stand_in(folder.path(), script).bounds(bounds);
        reader.file(&file, &Cancel::new()).unwrap_err()
    };
    let gave_up =
        "The 3D reader gave up on this STL file: it is damaged, or holds something it can't read.";
    for script in [
        "exit 3",
        "head -c 100 > /dev/null",
        "kill -SEGV $$",
        "echo",
        "printf 'aaaaaaaaaaaaaaaaaa'",
    ] {
        let error = read(script, Bounds::default());
        assert_eq!((error.kind, &*error.sentence), (Kind::Reader, gave_up), "{script}");
    }
    // A model, it says, and then something else.
    let error = read("printf '\\2\\0\\0\\0OT3D\\1\\0\\0\\0\\377\\377\\377'", Bounds::default());
    assert_eq!(error.sentence, "The 3D reader's answer couldn't be read.");
    let half = Duration::from_millis(500);
    let started = Instant::now();
    let error = read("exec sleep 100", Bounds { time: half, ..Bounds::default() });
    assert_eq!(error.sentence, "Reading this file took more than 0.5 seconds, so it was stopped.");
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// What the reader can still do once it has closed itself off, tried by the
/// program itself.
#[test]
fn the_process_has_no_way_out() {
    let Some(_closing) = can_be_closed_off() else { return };
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("file"), "in").unwrap();
    // Without a `SystemRoot` Windows has no network for anybody.
    let system = std::env::var_os("SystemRoot").unwrap_or_default();
    for environment in [Environment::empty(), Environment::empty().with("SystemRoot", system)] {
        let command = Command::new(PROGRAM, environment)
            .arg("--check")
            .arg(folder.path().as_os_str())
            .confined(Confined { memory: 1 << 30, processor: Duration::from_secs(60) });
        let finished = processes().run(Run::new(command), &Default::default()).unwrap();
        let said = String::from_utf8(finished.stdout).unwrap();
        assert_eq!(
            said.lines().collect::<Vec<_>>(),
            ["reading: refused", "writing: refused", "network: refused", "programs: refused"]
        );
        assert!(!folder.path().join("written").exists());
    }
}

/// It can't close itself off there, so it reads nothing.
#[cfg(windows)]
#[test]
fn a_reader_that_was_started_open_says_so() {
    let command = Command::new(PROGRAM, Environment::empty()).arg("--check").arg("nowhere");
    let finished = processes().run(Run::new(command), &Default::default()).unwrap();
    assert_eq!(finished.exit, Exit::Code(1));
    assert_eq!(finished.stdout.trim_ascii(), b"not closed");
}
