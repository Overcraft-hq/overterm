//! Claude Code asked for its limits, by the command that a person types: it asks its own
//! service, and writes what it hears into the file that they are read from. No secret is
//! read here and no address is called.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use overterm_platform::process::{Command, Environment, Keep, Processes, Run, Runner};

/// It is one request, and nothing waits for it.
const LONGEST: Duration = Duration::from_secs(20);

/// One for the app. Clones are the same.
#[derive(Clone)]
pub struct Asking {
    runner: Runner,
    /// Until it refuses the flag.
    takes_flag: Arc<AtomicBool>,
}

impl Asking {
    pub fn new(processes: &Processes) -> Self {
        Self { runner: Runner::new(processes, 1), takes_flag: Arc::new(AtomicBool::new(true)) }
    }

    /// For a thread that may wait. What came of it is in the file that it writes.
    pub fn ask(&self, program: &Path, environment: &Environment, home: &Path) {
        let run = |arguments: &[&str]| {
            let command = Command::new(program, environment.clone());
            let command = command.args(arguments.iter().copied()).directory(home);
            let run = Run::new(command).timeout(Some(LONGEST)).keep_stderr(Keep::First(4096));
            self.runner.run(run).wait()
        };
        if self.takes_flag.load(Ordering::Relaxed) {
            // Else each leaves a conversation, a few hundred in a month, in the list of those
            // that can be gone on with.
            let asked = run(&["-p", "/usage", "--no-session-persistence"]);
            let Ok(asked) = asked else { return };
            if asked.succeeded() || !refuses_flag(&String::from_utf8_lossy(&asked.stderr)) {
                return;
            }
            self.takes_flag.store(false, Ordering::Relaxed);
        }
        let _ = run(&["-p", "/usage"]);
    }
}

/// Whether a Claude Code from before the flag says so, and not that something else is wrong.
fn refuses_flag(says: &str) -> bool {
    says.contains("no-session-persistence") && says.to_lowercase().contains("unknown option")
}
