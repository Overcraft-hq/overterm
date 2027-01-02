use std::fmt;
use std::io::{self, PipeReader, PipeWriter};
use std::os::windows::io::OwnedHandle;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::processes::{Ending, Inner, Member, first_time};
use crate::process::{Command, Exit, ProcessError, ProcessId, Signal, Stream};

/// How long a closed child has to end by itself.
const GRACE: Duration = Duration::from_secs(2);

/// A program that runs beside the app. Dropped, it is closed.
pub struct Child {
    inner: Arc<Inner>,
    member: Arc<Member>,
    stdin: Option<PipeWriter>,
    stdout: Option<PipeReader>,
    stderr: Option<PipeReader>,
    closed: AtomicBool,
}

impl Child {
    pub(super) fn start(inner: &Arc<Inner>, mut command: Command) -> Result<Self, ProcessError> {
        let pipe = || io::pipe().map_err(ProcessError::io("open a pipe"));
        let (mut stdin, mut stdout, mut stderr) = (None, None, None);
        if matches!(command.stdin, Stream::Piped) {
            let (reader, writer) = pipe()?;
            command.stdin = Stream::File(OwnedHandle::from(reader).into());
            stdin = Some(writer);
        }
        if matches!(command.stdout, Stream::Piped) {
            let (reader, writer) = pipe()?;
            command.stdout = Stream::File(OwnedHandle::from(writer).into());
            stdout = Some(reader);
        }
        if matches!(command.stderr, Stream::Piped) {
            let (reader, writer) = pipe()?;
            command.stderr = Stream::File(OwnedHandle::from(writer).into());
            stderr = Some(reader);
        }
        let member = inner.start(command, None, Ending::by(Signal::Terminate))?;
        Ok(Self {
            inner: inner.clone(),
            member,
            stdin,
            stdout,
            stderr,
            closed: AtomicBool::new(false),
        })
    }

    pub fn id(&self) -> ProcessId {
        self.member.leader.id
    }

    /// Its stdin, once, when the command said [`Stream::Piped`]. Dropping the
    /// writer is the end the program reads. A write to a program that is gone
    /// answers `BrokenPipe`.
    pub fn take_stdin(&mut self) -> Option<PipeWriter> {
        self.stdin.take()
    }

    /// Its stdout, once. It has to be read: a full pipe stops the program.
    /// Its end comes when everything that holds it is gone, which may be long
    /// after the program: ask [`exit`](Self::exit) for that.
    pub fn take_stdout(&mut self) -> Option<PipeReader> {
        self.stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<PipeReader> {
        self.stderr.take()
    }

    pub fn is_running(&self) -> bool {
        self.exit().is_none()
    }

    /// How it ended, if it has.
    pub fn exit(&self) -> Option<Exit> {
        self.member.leader.exit()
    }

    /// Waits until it has ended.
    pub fn wait(&self) -> Exit {
        self.member.leader.wait(None).unwrap_or(Exit::Unknown)
    }

    /// Waits for `most` at most.
    pub fn wait_for(&self, most: Duration) -> Option<Exit> {
        self.member.leader.wait(Some(most))
    }

    /// [`Signal::Interrupt`] and [`Signal::Terminate`] press Ctrl-Break for
    /// it and what it started in its console, which takes a small program's
    /// start; [`Signal::Kill`] ends all of it. An error where it can't be
    /// done, none when it has ended.
    pub fn signal(&self, signal: Signal) -> io::Result<()> {
        self.inner.signal(&self.member, signal)
    }

    /// Ends it and what it started: asked, and killed two seconds later.
    /// Answers at once; [`Processes::shutdown`](super::Processes::shutdown)
    /// waits for the closes under way.
    pub fn close(&self) {
        self.close_within(GRACE);
    }

    /// The same with another time to end in.
    pub fn close_within(&self, grace: Duration) {
        if !first_time(&self.closed) {
            return;
        }
        let (inner, member) = (self.inner.clone(), self.member.clone());
        let end = move || inner.end(&member, member.ending.stop, grace);
        let spawned = std::thread::Builder::new().name("overterm-close".to_owned()).spawn(end);
        if spawned.is_err() {
            // No thread to be had: here, and without the grace.
            self.inner.end(&self.member, self.member.ending.stop, Duration::ZERO);
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.close();
    }
}

impl fmt::Debug for Child {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Child({}, {:?})", self.id(), self.exit())
    }
}
