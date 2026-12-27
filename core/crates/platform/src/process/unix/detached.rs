use std::fmt;
use std::io::{self, Write};
use std::sync::Arc;
use std::time::Duration;

use super::leader::Leader;
use super::processes::Inner;
use super::spawn::{Hold, Plan, collect_failed, exec_error, start_error};
use crate::process::{Command, Exit, ProcessError, ProcessId, Signal};

/// A detached program that hasn't started yet: a process that waits. Dropped,
/// it ends without ever becoming the program.
pub struct Held {
    inner: Arc<Inner>,
    leader: Option<Arc<Leader>>,
    hold: Option<Hold>,
    program: std::path::PathBuf,
    folder: Option<std::path::PathBuf>,
}

impl Held {
    pub(super) fn start(inner: &Arc<Inner>, command: Command) -> Result<Self, ProcessError> {
        let (program, folder) = (command.program.clone(), command.directory.clone());
        let plan = Plan::new(command)?.in_a_session();
        if inner.is_quitting() {
            return Err(ProcessError::Quitting);
        }
        let (pid, hold) = plan
            .fork(None, true)
            .map_err(|error| start_error(&program, folder.as_deref(), error))?;
        Ok(Self {
            inner: inner.clone(),
            leader: Some(Arc::new(Leader::new(pid))),
            hold,
            program,
            folder,
        })
    }

    /// Its number and start, which stay the same once it runs. Until then the
    /// program it runs is the app's own.
    pub fn id(&self) -> ProcessId {
        self.leader.as_ref().map_or(ProcessId { pid: 0, start: 0, boot: 0 }, |leader| leader.id)
    }

    /// Whether it goes on however the app goes: it does here, in a session of
    /// its own. Only an app that was started as a service of systemd's takes
    /// it along when it ends, unless that service says otherwise
    /// (`KillMode=`), and this doesn't look for that.
    pub fn outlives_the_app(&self) -> bool {
        true
    }

    /// Lets it become its program.
    pub fn release(mut self) -> Result<Detached, ProcessError> {
        let (Some(Hold { mut go, failed }), Some(leader)) = (self.hold.take(), self.leader.take())
        else {
            return Err(ProcessError::Refused("it was let go already"));
        };
        let started = go.write_all(&[1]).and_then(|()| {
            drop(go);
            exec_error(failed)
        });
        match started {
            Ok(()) => Ok(Detached { inner: self.inner.clone(), leader }),
            Err(error) => {
                leader.wait(None);
                leader.collect();
                Err(start_error(&self.program, self.folder.as_deref(), error))
            }
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let (Some(hold), Some(leader)) = (self.hold.take(), self.leader.take()) {
            // The closed pipe ends it.
            drop(hold);
            leader.wait(Some(Duration::from_secs(1)));
            if leader.exit().is_none() {
                let _ = leader.signal(Signal::Kill);
                if let Some(pid) = rustix::process::Pid::from_raw(leader.id.pid.cast_signed()) {
                    collect_failed(pid);
                }
            }
            leader.collect();
        }
    }
}

impl fmt::Debug for Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Held({})", self.id())
    }
}

/// A program that outlives the app. Nothing here ends it by itself: not a
/// drop, not a shutdown, not the warden.
pub struct Detached {
    inner: Arc<Inner>,
    leader: Arc<Leader>,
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

    /// Signals its whole group.
    pub fn signal(&self, signal: Signal) -> io::Result<()> {
        self.leader.signal(signal)
    }
}

impl Drop for Detached {
    fn drop(&mut self) {
        // Collected when it ends, or it would stay a zombie as long as the app.
        self.inner.let_go(self.leader.clone());
    }
}

impl fmt::Debug for Detached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Detached({}, {:?})", self.id(), self.exit())
    }
}

impl ProcessId {
    /// Kills each of [`session`](Self::session)'s processes. `false` when none
    /// is left.
    pub fn kill_session(&self) -> bool {
        self.signal_session(Signal::Kill).unwrap_or(false)
    }

    /// Each while it is still that process.
    pub(super) fn signal_session(&self, signal: Signal) -> io::Result<bool> {
        let mut sent = Ok(false);
        for id in self.session() {
            let Some(pid) = rustix::process::Pid::from_raw(id.pid.cast_signed()) else { continue };
            if !id.is_running() {
                continue;
            }
            match rustix::process::kill_process(pid, super::leader::number(signal)) {
                Ok(()) => sent = Ok(true),
                Err(rustix::io::Errno::SRCH) => {}
                Err(error) if matches!(sent, Ok(false)) => sent = Err(error.into()),
                Err(_) => {}
            }
        }
        sent
    }
}
