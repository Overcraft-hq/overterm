//! What is there when a detached program ends, though the app may not be: the
//! app's own program again, started with an argument of its own beside the
//! warden's. It leads the session that the program is in.
//!
//! An interrupt comes to the whole session, as Ctrl-C does in a terminal. The
//! launcher has a handler for it and goes on waiting. It could as well ignore
//! it, if that weren't inherited: the program would never hear one.

use std::ffi::{OsStr, OsString};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::spawn::LEFT_WAITING;
use crate::process::{Command, Exit, Outcome, ProcessId, Signal};

pub(super) const ARGUMENT: &str = "--overterm-launch";

/// How long what is killed may take to be gone. It is, within moments, or it is
/// stuck in the kernel for good.
const MOST: Duration = Duration::from_secs(1);

/// The launcher in place of `command`, with all that was to be the program's:
/// its environment, folder, streams and descriptors go through it.
pub(super) fn command(launcher: &Path, command: Command, outcome: &Path) -> Command {
    let mut words: Vec<OsString> = vec![
        ARGUMENT.into(),
        outcome.into(),
        command.arg0.unwrap_or_else(|| command.program.clone().into()),
        command.program.into(),
    ];
    words.extend(command.arguments);
    Command { program: launcher.to_owned(), arg0: None, arguments: words, ..command }
}

/// The launcher's whole life. What it ends with is as the program did, for an
/// app that is still there to see it.
pub(super) fn launch(mut arguments: impl Iterator<Item = OsString>) -> i32 {
    // Its streams are the program's, and get no word of its own.
    std::panic::set_hook(Box::new(|_| {}));
    let (Some(file), Some(arg0), Some(program)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        return 125;
    };
    hear();
    let outcome = if HEARD.load(Ordering::Relaxed) {
        Outcome::Interrupted
    } else {
        run(&arg0, &program, arguments)
    };
    // Nobody is there to be told that it can't be written.
    let _ = outcome.write(&PathBuf::from(file));
    outcome.code()
}

fn run(arg0: &OsStr, program: &OsStr, arguments: impl Iterator<Item = OsString>) -> Outcome {
    // The standard library's: it passes on all that was handed to this one, and
    // leaves the program in this session and group. An interrupt that comes
    // right now is lost: sent on it might be heard twice, and at the second
    // Terraform gives up without tidying.
    let started = std::process::Command::new(program).arg0(arg0).args(arguments).spawn();
    let mut program = match started {
        Ok(program) => program,
        Err(error) => return Outcome::NotStarted(error.raw_os_error().unwrap_or(0)),
    };
    let exit = program.wait().ok().and_then(|status| {
        status.code().map(Exit::Code).or_else(|| status.signal().map(Exit::Signal))
    });
    end_the_rest();
    Outcome::Ended(exit.unwrap_or(Exit::Unknown))
}

/// Ends what the program left behind, wherever its parents are.
fn end_the_rest() {
    let this = ProcessId::current();
    let until = Instant::now() + MOST;
    loop {
        // Each time those it hasn't seen yet, too.
        let mut rest = this.session();
        rest.retain(|id| *id != this);
        if rest.is_empty() || Instant::now() > until {
            return;
        }
        for id in rest {
            let _ = id.signal(Signal::Kill);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

static HEARD: AtomicBool = AtomicBool::new(false);

/// From here on the launcher outlives what the program may end at. What came
/// before was kept back ([`LEFT_WAITING`]) and is heard now.
#[allow(unsafe_code, reason = "setting signals' handlers and this process's mask")]
fn hear() {
    extern "C" fn note(_: libc::c_int) {
        HEARD.store(true, Ordering::Relaxed);
    }
    let handler: extern "C" fn(libc::c_int) = note;
    // SAFETY: both structures are written before they are read; the handler
    // does nothing but set a flag; this process has one thread.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handler as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&raw mut action.sa_mask);
        let mut none = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        libc::sigemptyset(none.as_mut_ptr());
        for signal in LEFT_WAITING {
            libc::sigaction(signal, &raw const action, std::ptr::null_mut());
        }
        libc::sigprocmask(libc::SIG_SETMASK, none.as_ptr(), std::ptr::null_mut());
    }
}
