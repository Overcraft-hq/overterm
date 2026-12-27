#![allow(unsafe_code, reason = "letting a suspended program go")]

use std::fmt;
use std::io;
use std::os::windows::io::OwnedHandle;
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::System::Threading::ResumeThread;

use super::job::Job;
use super::leader::Leader;
use super::processes::Inner;
use super::spawn::{How, Plan, start_error};
use crate::process::{Command, Exit, ProcessError, ProcessId, Signal};
use crate::win32::raw;

/// A detached program that hasn't begun: suspended before its first
/// instruction. Dropped, it ends without ever having run. Until it is let go
/// it is in a job that ends with the app.
pub struct Held {
    inner: Arc<Inner>,
    leader: Option<Leader>,
    thread: OwnedHandle,
    is_in_anothers: bool,
}

impl Held {
    pub(super) fn start(inner: &Arc<Inner>, command: Command) -> Result<Self, ProcessError> {
        let (program, folder) = (command.program.clone(), command.directory.clone());
        if command.confined.is_some() {
            return Err(ProcessError::Refused("a confined program ends with the app"));
        }
        if command.lent.is_some() {
            return Err(ProcessError::Refused("nobody would delete what the program reads"));
        }
        let plan = Plan::new(command)?;
        if inner.is_quitting() {
            return Err(ProcessError::Quitting);
        }
        let job = Job::new().map_err(ProcessError::io("make a job for a program"))?;
        let (started, thread) = plan
            .start(How::Held, &job)
            .map_err(|error| start_error(&program, folder.as_deref(), error))?;
        let is_in_anothers = started.is_in_anothers;
        let leader = Some(Leader::new(started, job));
        Ok(Self { inner: inner.clone(), leader, thread, is_in_anothers })
    }

    /// Its number and start, which stay the same once it runs.
    pub fn id(&self) -> ProcessId {
        self.leader.as_ref().map_or(ProcessId { pid: 0, start: 0, boot: 0 }, |leader| leader.id)
    }

    /// Whether it goes on however the app goes. Not where whoever started the
    /// app put it in a job that lets nobody out: such a job may end all that is
    /// in it together, and nothing tells whether this one does. To be said
    /// before the program is let go, when it would matter.
    pub fn outlives_the_app(&self) -> bool {
        !self.is_in_anothers
    }

    /// Lets it run. A program that isn't there was an error at the start
    /// already.
    pub fn release(mut self) -> Result<Detached, ProcessError> {
        let Some(leader) = self.leader.take() else {
            return Err(ProcessError::Refused("it was let go already"));
        };
        // First: an app that dies between the two leaves one that never ran.
        leader.job.let_go().map_err(ProcessError::io("let a program go"))?;
        // SAFETY: the handle is its first thread's.
        if unsafe { ResumeThread(raw(&self.thread)) } == u32::MAX {
            let source = io::Error::last_os_error();
            let _ = leader.kill();
            return Err(ProcessError::Io { doing: "let a program go", source });
        }
        Ok(Detached { inner: self.inner.clone(), leader })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(leader) = self.leader.take() {
            let _ = leader.kill();
            leader.wait(Some(Duration::from_secs(1)));
        }
    }
}

impl fmt::Debug for Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Held({})", self.id())
    }
}

/// A program that outlives the app. Nothing here ends it by itself: not a
/// drop, not a shutdown, not the app's death.
pub struct Detached {
    inner: Arc<Inner>,
    leader: Leader,
}

impl Detached {
    /// Kept in a file, it finds the program again in the app's next run:
    /// [`ProcessId::is_running`], [`ProcessId::session`]. How it ended only
    /// the run that started it can know; a launcher that writes the exit code
    /// to a file tells the next.
    pub fn id(&self) -> ProcessId {
        self.leader.id
    }

    pub fn exit(&self) -> Option<Exit> {
        self.leader.exit()
    }

    pub fn wait(&self) -> Exit {
        self.leader.wait(None).unwrap_or(Exit::Unknown)
    }

    pub fn wait_for(&self, most: Duration) -> Option<Exit> {
        self.leader.wait(Some(most))
    }

    /// As [`Child::signal`](super::Child::signal).
    pub fn signal(&self, signal: Signal) -> io::Result<()> {
        self.inner.press(&self.leader, signal)
    }
}

impl fmt::Debug for Detached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Detached({}, {:?})", self.id(), self.exit())
    }
}
