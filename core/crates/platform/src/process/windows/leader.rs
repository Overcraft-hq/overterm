//! One child: the first of its group, and the job all of it is in.

#![allow(unsafe_code, reason = "asking for a process's exit code")]

use std::io;
use std::os::windows::io::OwnedHandle;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::GetExitCodeProcess;

use super::container::Passing;
use super::job::Job;
use super::spawn::Started;
use crate::process::{Exit, ProcessId};
use crate::sealed::Lent;
use crate::win32::{raw, wait_for};

/// The code a process that has ended ended with.
pub(super) fn code(process: HANDLE) -> Option<u32> {
    let mut code = 0;
    // SAFETY: `code` is there to be written to.
    unsafe { GetExitCodeProcess(process, &raw mut code) }.ok()?;
    Some(code)
}

/// A child of this process. While its handle is open its number is nobody
/// else's, ended or not.
pub(super) struct Leader {
    pub(super) id: ProcessId,
    process: OwnedHandle,
    pub(super) job: Job,
    /// Told to end because the app is quitting.
    pub(super) quitting: AtomicBool,
    /// When it was first asked to end.
    asked: OnceLock<Instant>,
    /// Both after the job, whose end is the program's.
    _passing: Option<Passing>,
    _lent: Option<Lent>,
}

impl Leader {
    pub(super) fn new(started: Started, job: Job) -> Self {
        let start = super::id::started(raw(&started.process)).unwrap_or(0);
        Self {
            id: ProcessId { pid: started.pid, start, boot: 0 },
            process: started.process,
            job,
            quitting: AtomicBool::new(false),
            asked: OnceLock::new(),
            _passing: started.passing,
            _lent: started.lent,
        }
    }

    /// Signalled once it has ended.
    pub(super) fn raw(&self) -> HANDLE {
        raw(&self.process)
    }

    pub(super) fn exit(&self) -> Option<Exit> {
        self.wait(Some(Duration::ZERO))
    }

    pub(super) fn wait(&self, most: Option<Duration>) -> Option<Exit> {
        wait_for(&[self.raw()], most)?;
        Some(code(self.raw()).map_or(Exit::Unknown, |code| Exit::Code(code.cast_signed())))
    }

    /// Ends it and everything it started. No error when nothing is left.
    pub(super) fn kill(&self) -> io::Result<()> {
        self.job.terminate()
    }

    /// Whether nobody has asked it to end yet: from here on somebody has. It
    /// is asked once: a cancel and a quit may come together, and at a second
    /// Ctrl-Break Terraform gives up without tidying. Only a person who insists
    /// asks again.
    pub(super) fn is_to_be_asked(&self) -> bool {
        self.asked.set(Instant::now()).is_ok()
    }

    pub(super) fn asked(&self) -> Option<Instant> {
        self.asked.get().copied()
    }

    pub(super) fn told_to_quit(&self) -> bool {
        self.quitting.load(Ordering::Acquire)
    }
}
