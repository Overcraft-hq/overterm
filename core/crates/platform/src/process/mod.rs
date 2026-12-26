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
//! # What Windows will change
//!
//! It answers [`ProcessError::NotYet`] today. What the interface leaves room for:
//!
//! - A job object is the group. `KILL_ON_JOB_CLOSE` ends the children when
//!   the app dies, however it dies, so there is no warden; what is detached
//!   is started outside the job (`CREATE_BREAKAWAY_FROM_JOB`).
//! - There are no signals. [`Signal::Interrupt`] becomes Ctrl-Break, sent to
//!   the group; [`Signal::Terminate`] has no counterpart and will do the
//!   same; [`Signal::Kill`] ends the job. The others answer an error.
//! - [`Exit::Signal`] never comes: a killed program has a code.
//! - A pty is a ConPTY: two pipes and a console. It has no foreground group,
//!   so [`Pty::foreground`] is `None`, and its hang-up is `ClosePseudoConsole`,
//!   which can block until the output is read.
//! - No numbered descriptors, no name other than the program's path, one
//!   command line in place of the arguments (quoted for the C runtime).

mod cancel;
mod command;
mod id;
mod run;
mod runner;
mod service;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{Child, Detached, Held, Processes, Pty, PtyReader, PtyWriter, warden};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Child, Detached, Held, Processes, Pty, PtyReader, PtyWriter, warden};

use std::fmt;
use std::io;
use std::path::PathBuf;

pub use cancel::Cancel;
pub use command::{Command, Environment, Stream, find_program};
pub use id::{NotAProcessId, ProcessId};
pub use run::{Finished, Keep, Leftovers, Run, Stopped};
pub use runner::{Runner, Running};
pub use service::{Pool, Pooled, Ready, Service, ServiceError, ServiceStart};

/// What can be sent to a child's group.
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

/// How a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    /// Ended by this signal, by its system's number.
    Signal(i32),
    /// It is gone, and something else in this process collected its end.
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
    #[error("{0} can't be done on Windows yet")]
    NotYet(&'static str),
}

impl ProcessError {
    #[cfg_attr(windows, expect(dead_code, reason = "until processes start on Windows"))]
    pub(crate) fn io(doing: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io { doing, source }
    }
}
