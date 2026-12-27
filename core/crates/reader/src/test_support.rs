//! What the tests of a program made with this share.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Command, Confined, Environment, Exit, Finished, Processes, Run};

pub fn processes() -> Processes {
    Processes::new(Guard::Nobody).expect("processes")
}

/// Windows closes a program off only with a container's profile in the registry
/// of whoever runs this, for as long as the program runs. So what starts one
/// runs there only where somebody has said that it may.
pub fn can_be_closed_off() -> Option<Closing> {
    if cfg!(windows) && std::env::var_os("OVERTERM_CONFINED_TESTS").is_none() {
        eprintln!("skipped: OVERTERM_CONFINED_TESTS isn't set");
        return None;
    }
    CLOSING.fetch_add(1, Ordering::SeqCst);
    Some(Closing)
}

/// How many tests may have such a program now.
static CLOSING: AtomicUsize = AtomicUsize::new(0);

/// The last one waits until nothing is left of the profile, for it goes a
/// moment after the last program, and with this process nobody would do it.
#[derive(Debug)]
pub struct Closing;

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

/// What the program can still do once it has closed itself off, tried by
/// itself: nothing, or this panics. `rest` goes behind the folder's name.
pub fn has_no_way_out(program: &Path, folder: &Path, rest: &[&str]) {
    std::fs::write(folder.join("file"), "in").expect("a file to be read");
    // Without a `SystemRoot` Windows has no network for anybody.
    let system = std::env::var_os("SystemRoot").unwrap_or_default();
    for environment in [Environment::empty(), Environment::empty().with("SystemRoot", system)] {
        let command = Command::new(program, environment)
            .arg("--check")
            .arg(folder.as_os_str())
            .args(rest)
            .confined(Confined { memory: 1 << 30, processor: Duration::from_secs(60) });
        let finished = run(command);
        assert_eq!(
            String::from_utf8_lossy(&finished.stdout).lines().collect::<Vec<_>>(),
            ["reading: refused", "writing: refused", "network: refused", "programs: refused"]
        );
        assert!(!folder.join("written").exists());
    }
}

/// On Windows it can't close itself off, so it reads nothing: or this panics.
pub fn says_that_it_is_open(program: &Path) {
    let finished = run(Command::new(program, Environment::empty()).arg("--check").arg("nowhere"));
    assert_eq!(finished.exit, Exit::Code(1));
    assert_eq!(finished.stdout.trim_ascii(), b"not closed");
}

fn run(command: Command) -> Finished {
    processes().run(Run::new(command), &Default::default()).expect("the program runs")
}
