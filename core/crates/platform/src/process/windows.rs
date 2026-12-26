//! Windows' side: it compiles, and says "not yet". The module's documentation
//! says what will be behind it.

use std::convert::Infallible;
use std::fmt;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Cancel, Command, Exit, Finished, ProcessError, ProcessId, PtySize, Run, Signal};

/// See the Unix side. There will be no warden: a job object does its work.
pub mod warden {
    use super::PathBuf;

    /// Nothing to do on Windows.
    pub fn run_if_asked() {}

    #[derive(Debug, Clone)]
    pub enum Guard {
        ThisProgram,
        Program(PathBuf),
        Nobody,
    }
}

/// Starts nothing yet: every start answers [`ProcessError::NotYet`].
#[derive(Clone, Debug)]
pub struct Processes(());

const PROCESSES: ProcessError = ProcessError::NotYet("starting programs");

impl Processes {
    pub fn new(_guard: warden::Guard) -> Result<Self, ProcessError> {
        Ok(Self(()))
    }

    pub fn run(&self, _run: Run, _cancel: &Cancel) -> Result<Finished, ProcessError> {
        Err(PROCESSES)
    }

    pub fn spawn(&self, _command: Command) -> Result<Child, ProcessError> {
        Err(PROCESSES)
    }

    pub fn open_pty(&self, _command: Command, _size: PtySize) -> Result<Pty, ProcessError> {
        Err(ProcessError::NotYet("opening a terminal"))
    }

    pub fn hold_detached(&self, _command: Command) -> Result<Held, ProcessError> {
        Err(PROCESSES)
    }

    pub fn shutdown(&self, _grace: Duration) {}

    pub fn running(&self) -> Vec<ProcessId> {
        Vec::new()
    }
}

impl ProcessId {
    /// This process. Its start isn't read yet, so it equals no other id.
    pub fn current() -> Self {
        Self { pid: std::process::id(), start: 0, boot: 0 }
    }

    pub fn of(_pid: u32) -> Option<Self> {
        None
    }

    pub fn is_running(&self) -> bool {
        false
    }

    pub fn program(&self) -> Option<PathBuf> {
        None
    }

    pub fn session(&self) -> Vec<ProcessId> {
        Vec::new()
    }

    pub fn signal_session(&self, _signal: Signal) -> bool {
        false
    }
}

/// None is ever made, so none of its methods is ever called.
macro_rules! not_yet {
    ($($(#[$doc:meta])* $name:ident),*) => {$(
        $(#[$doc])*
        pub struct $name(Infallible);

        impl fmt::Debug for $name {
            fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self.0 {}
            }
        }
    )*};
}

not_yet!(Child, Held, Detached, Pty, PtyReader, PtyWriter);

impl Child {
    pub fn id(&self) -> ProcessId {
        match self.0 {}
    }

    pub fn take_stdin(&mut self) -> Option<PipeWriter> {
        match self.0 {}
    }

    pub fn take_stdout(&mut self) -> Option<PipeReader> {
        match self.0 {}
    }

    pub fn take_stderr(&mut self) -> Option<PipeReader> {
        match self.0 {}
    }

    pub fn is_running(&self) -> bool {
        match self.0 {}
    }

    pub fn exit(&self) -> Option<Exit> {
        match self.0 {}
    }

    pub fn wait(&self) -> Exit {
        match self.0 {}
    }

    pub fn wait_for(&self, _most: Duration) -> Option<Exit> {
        match self.0 {}
    }

    pub fn signal(&self, _signal: Signal) -> io::Result<()> {
        match self.0 {}
    }

    pub fn close(&self) {
        match self.0 {}
    }

    pub fn close_within(&self, _grace: Duration) {
        match self.0 {}
    }
}

impl Held {
    pub fn id(&self) -> ProcessId {
        match self.0 {}
    }

    pub fn release(self) -> Result<Detached, ProcessError> {
        match self.0 {}
    }
}

impl Detached {
    pub fn id(&self) -> ProcessId {
        match self.0 {}
    }

    pub fn exit(&self) -> Option<Exit> {
        match self.0 {}
    }

    pub fn wait(&self) -> Exit {
        match self.0 {}
    }

    pub fn wait_for(&self, _most: Duration) -> Option<Exit> {
        match self.0 {}
    }

    pub fn signal(&self, _signal: Signal) -> io::Result<()> {
        match self.0 {}
    }
}

impl Pty {
    pub fn id(&self) -> ProcessId {
        match self.0 {}
    }

    pub fn reader(&self) -> PtyReader {
        match self.0 {}
    }

    pub fn writer(&self) -> PtyWriter {
        match self.0 {}
    }

    pub fn resize(&self, _size: PtySize) -> io::Result<()> {
        match self.0 {}
    }

    pub fn size(&self) -> io::Result<PtySize> {
        match self.0 {}
    }

    pub fn foreground(&self) -> Option<u32> {
        match self.0 {}
    }

    pub fn asks_for_password(&self) -> bool {
        match self.0 {}
    }

    pub fn device(&self) -> &Path {
        match self.0 {}
    }

    pub fn exit(&self) -> Option<Exit> {
        match self.0 {}
    }

    pub fn wait(&self) -> Exit {
        match self.0 {}
    }

    pub fn wait_for(&self, _most: Duration) -> Option<Exit> {
        match self.0 {}
    }

    pub fn signal(&self, _signal: Signal) -> io::Result<()> {
        match self.0 {}
    }

    pub fn hang_up(&self) {
        match self.0 {}
    }
}

impl Read for PtyReader {
    fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
        match self.0 {}
    }
}

impl Write for PtyWriter {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        match self.0 {}
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.0 {}
    }
}
