//! What is there when a detached program ends, though the app may not be: the
//! app's own program again, started with an argument of its own beside the
//! warden's. It leads the session that the program is in.
//!
//! An interrupt comes to the whole session, as Ctrl-C does in a terminal. The
//! launcher has a handler for it and goes on waiting. It could as well ignore
//! it, if that weren't inherited: the program would never hear one.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::spawn::{LEFT_WAITING, while_busy};
use crate::process::outcome::Rest;
use crate::process::{Began, Command, Exit, Outcome, ProcessId};

pub(super) const ARGUMENT: &str = "--overterm-launch";

/// How long what is killed may take to be gone. It is, within moments, or it is
/// stuck in the kernel for good.
const MOST: Duration = Duration::from_secs(1);

/// The launcher in place of `command`, with all that was to be the program's:
/// its environment, folder, streams and descriptors go through it.
pub(super) fn command(launcher: &Path, command: Command, outcome: &Path, helpers: &str) -> Command {
    let mut words: Vec<OsString> = vec![
        ARGUMENT.into(),
        outcome.into(),
        helpers.into(),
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
    let mut next = || arguments.next();
    let (Some(file), Some(helpers), Some(arg0), Some(program)) = (next(), next(), next(), next())
    else {
        return 125;
    };
    let (file, helpers) = (PathBuf::from(file), helpers.to_string_lossy());
    hear();
    let not_started = |error: io::Error| Outcome::NotStarted(error.raw_os_error().unwrap_or(0));
    let outcome = if HEARD.load(Ordering::Relaxed) {
        Outcome::Interrupted
    } else if let Err(error) = Began::Starting.write(&file) {
        // Whoever comes after couldn't tell whether it had.
        not_started(error)
    } else {
        run(&arg0, &program, arguments, &file).unwrap_or_else(not_started)
    };
    let (outcome, left) = match outcome {
        Outcome::Ended(_) => end_the_rest(outcome, &file, Path::new(&program), &helpers),
        Outcome::NotStarted(_) | Outcome::Interrupted => (outcome, Vec::new()),
    };
    // Nobody is there to be told that it can't be written. An app that is still there
    // sees the code.
    let _ = outcome.write(&file, &left);
    outcome.code()
}

fn run(
    arg0: &OsStr,
    program: &OsStr,
    arguments: impl Iterator<Item = OsString>,
    file: &Path,
) -> io::Result<Outcome> {
    // The standard library's: it passes on all that was handed to this one, and
    // leaves the program in this session and group. An interrupt that comes
    // right now is lost: sent on it might be heard twice, and at the second
    // Terraform gives up without tidying. So whoever sends one waits until it is
    // written down that the program is there.
    let mut command = std::process::Command::new(program);
    command.arg0(arg0).args(arguments);
    let mut program = while_busy(|| command.spawn())?;
    if let Some(id) = ProcessId::of(program.id()) {
        let _ = Began::As(id).write(file);
    }
    let exit = program.wait().ok().and_then(|status| {
        status.code().map(Exit::Code).or_else(|| status.signal().map(Exit::Signal))
    });
    Ok(Outcome::Ended(exit.unwrap_or(Exit::Unknown)))
}

/// Ends the helpers that the program left behind, wherever their parents are, and
/// says what else it did. Where the program itself is still there, for only something
/// before it has ended, that is waited for, and how it ends nobody can know.
fn end_the_rest(
    mut outcome: Outcome,
    file: &Path,
    program: &Path,
    helpers: &str,
) -> (Outcome, Vec<ProcessId>) {
    let this = ProcessId::current();
    let mut until = Instant::now() + MOST;
    loop {
        // Each time those it hasn't seen yet, too.
        let mut rest = this.session();
        rest.retain(|id| *id != this);
        let Rest { program, helpers, others } = Rest::of(rest, program, helpers);
        if let Some(id) = program {
            outcome = Outcome::Ended(Exit::Unknown);
            let _ = Began::As(id).write(file);
            while id.is_running() {
                std::thread::sleep(Duration::from_millis(50));
            }
            until = Instant::now() + MOST;
            continue;
        }
        if helpers.is_empty() || Instant::now() > until {
            return (outcome, others);
        }
        for id in helpers {
            id.kill();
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
