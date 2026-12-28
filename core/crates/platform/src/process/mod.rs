//! Processes, and ptys.
//!
//! Everything goes through one [`Processes`], made at the app's start and
//! cloned to who needs it:
//!
//! | To | Use |
//! |---|---|
//! | run a program to its end and have its output | [`Runner::run`] (a future), or [`Processes::run`] on a thread of your own |
//! | talk to a program while it runs | [`Processes::spawn`] → [`Child`] |
//! | keep a tunnel or a proxy open | [`Service::start`], in a [`Pool`] |
//! | open a terminal | [`Processes::open_pty`] → [`Pty`] |
//! | start what must outlive the app | [`Processes::hold_detached`] → [`Held::release`] |
//! | the same, and learn how it ended even when the app was gone by then | [`Processes::hold_launched`], [`Outcome`] |
//! | find that again in the app's next run | [`Held::id`], kept in a file, and [`Processes::signal_session`] |
//!
//! # What is promised
//!
//! - A child leads a process group of its own, and is signalled as a group:
//!   what it started ends with it, reparented or not. A number is never
//!   signalled once it could be another's: a child isn't collected before its
//!   group has been dealt with, and a process that left the group is
//!   remembered by its number *and* its start.
//! - It gets the environment, folder, streams and descriptors it was given,
//!   the signals as a new process has them, and nothing else of the app's.
//! - What is started here ends with the app: at [`Processes::shutdown`], and
//!   when the app is killed or crashes, by the [`warden`].
//!
//! # Blocking, not async
//!
//! Waiting for a process blocks a thread here, and one thread is all a run
//! needs: it polls the pipes, the exit, the cancel and the clock together. An
//! async interface would choose an executor for ten crates, and each of the
//! three systems has its own idea of waiting for a process. [`Runner`] is the
//! bridge: its futures belong to no executor.
//!
//! # What is otherwise on Windows
//!
//! - **A job object is the group.** What a child starts is in it whoever its
//!   parent is by then, and the system ends all of it when the app goes,
//!   however it goes: there is no warden. Only a program that asks to be
//!   apart as it starts another (`CREATE_BREAKAWAY_FROM_JOB`) leaves it, as a
//!   daemon does elsewhere. Git's bash asks that for all it starts: see
//!   [`Pty::hang_up`].
//! - **Whoever started the app may have it in a job of theirs**, and what is
//!   to outlive the app then has to be let out of that:
//!   [`Held::outlives_the_app`] says whether it was.
//! - **A window outlives the terminal it was opened from** ([`Pty::hang_up`]),
//!   as elsewhere, but not an app that is killed: then the system does it all,
//!   and it ends whatever is in the job.
//! - **There are two ways to ask a program to end.** [`Signal::Interrupt`] and
//!   [`Signal::Terminate`] are both Ctrl-Break, and one in a terminal is told
//!   that its console closes. A program with no console (one with only a
//!   window) can't be asked, and is killed at once. Go's programs
//!   (`terraform`, `kubectl`, `docker`) take Ctrl-Break for an interrupt;
//!   most others end at it.
//! - **Nothing can be suspended**: [`Signal::unavailable`] says so, for the
//!   interface to say it. [`Signal::HangUp`] is a terminal's alone.
//! - **[`Exit::Signal`] never comes**: what was killed here has the code 137,
//!   as a shell says it of a killed program; one that crashed has the
//!   system's number for it (`0xC0000005`, a negative code), and one that
//!   ended by Ctrl-Break `0xC000013A`.
//! - **A terminal is a `ConPTY`**: a console of the system's, which reads the
//!   program's output and writes it again in its own words.
//!   [`Pty::device`] and [`Pty::asks_for_password`] have nothing to say, and
//!   [`Pty::foreground`] is a good guess. Before Windows 11 24H2 it ends with its shell.
//! - **One command line in place of the arguments**: [`Command::arg`] quotes
//!   for the C runtime's rules; `cmd.exe` has others (`Command::raw`), which
//!   are kept to when a `.cmd` or `.bat` is started. For those that npm and its
//!   like make it isn't needed: [`Shim`].
//! - No numbered descriptors, and no name other than the program's path. A
//!   child can be given a file to keep open (`Command::keeps_open`).
//! - **A program can't close itself off** from the person's files and from the
//!   network, as one can elsewhere: it is started so ([`Command::confined`]).
//! - A child gets no variable but its own here too, and many programs fail
//!   without `SystemRoot`.

mod cancel;
mod command;
mod id;
mod insist;
mod login;
mod outcome;
mod run;
mod runner;
mod service;
mod shim;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{Child, Detached, Held, Processes, Pty, PtyReader, PtyWriter, session_of, warden};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Child, Detached, Held, Processes, Pty, PtyReader, PtyWriter, warden};

use std::fmt;
use std::io;
use std::path::PathBuf;

pub use cancel::Cancel;
pub use command::{Command, Confined, Environment, Stream, find_program};
pub use id::{NotAProcessId, ProcessId};
pub use insist::{Insist, Pressed};
pub use login::login_environment;
pub use outcome::{Began, Outcome};
pub use run::{Finished, Keep, Leftovers, Run, Stopped};
pub use runner::{Runner, Running};
pub use service::{Pool, Pooled, Ready, Service, ServiceError, ServiceStart};
pub use shim::Shim;

/// What can be sent to a child's group. Not all of it on every system:
/// [`unavailable`](Self::unavailable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// As Ctrl-C.
    Interrupt,
    Terminate,
    /// It can't be refused, and nothing is tidied up.
    Kill,
    /// The terminal went away.
    HangUp,
    Suspend,
    Continue,
}

impl Signal {
    /// Why this system can't send it to any program, in words for a person;
    /// `None` where it can. What asks for it is shown greyed, with this.
    pub fn unavailable(self) -> Option<&'static str> {
        match self {
            Self::Suspend | Self::Continue if cfg!(windows) => {
                Some("Windows has no way to suspend a program and what it started")
            }
            _ => None,
        }
    }
}

/// How a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    /// Ended by this signal, by its system's number.
    Signal(i32),
    /// It is gone, and something else in this process collected its end; or it
    /// was let go, and has yet to end.
    Unknown,
}

impl Exit {
    pub fn succeeded(self) -> bool {
        self == Self::Code(0)
    }

    /// As a shell says it: the code, or 128 and the signal.
    pub fn shell_code(self) -> Option<i32> {
        match self {
            Self::Code(code) => Some(code),
            Self::Signal(signal) => Some(128 + signal),
            Self::Unknown => None,
        }
    }
}

impl fmt::Display for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Code(code) => write!(f, "exit code {code}"),
            Self::Signal(signal) => write!(f, "ended by signal {signal}"),
            Self::Unknown => write!(f, "ended, its exit unknown"),
        }
    }
}

/// A terminal's size: cells, and pixels for the programs that draw pictures
/// (0 when not known).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub rows: u16,
    pub columns: u16,
    pub width: u16,
    pub height: u16,
}

impl PtySize {
    pub fn cells(rows: u16, columns: u16) -> Self {
        Self { rows, columns, width: 0, height: 0 }
    }
}

/// No message carries an argument, a variable or output.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ProcessError {
    #[error("{program} could not start: {source}", program = program.display())]
    Start { program: PathBuf, source: io::Error },
    #[error("{program} could not start: there is no folder {folder}", program = program.display(), folder = folder.display())]
    NoFolder { program: PathBuf, folder: PathBuf },
    /// What was asked for can't be: a program that is no full path, a
    /// descriptor numbered below 3, a detached program's output in a pipe.
    #[error("{0}")]
    Refused(&'static str),
    /// Cancelled before it started. After that a run answers how it ended,
    /// with [`Stopped::Cancelled`].
    #[error("cancelled")]
    Cancelled,
    /// After [`Processes::shutdown`] nothing starts.
    #[error("the app is quitting")]
    Quitting,
    #[error("could not {doing}: {source}")]
    Io { doing: &'static str, source: io::Error },
    /// A caller's `on_stdout` or `on_stderr` did; the program was ended.
    #[error("the code that listened to the program panicked")]
    Panicked,
}

impl ProcessError {
    pub(crate) fn io(doing: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io { doing, source }
    }
}
