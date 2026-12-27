//! What ends the children when the app is killed.
//!
//! A killed or crashed app runs no code of its own, so another process has to
//! notice: a small one, started from the app's own program before any child.
//! The app holds one end of a pipe and never writes its end-of-file; the
//! system does, however the app goes. The warden then ends every group it was
//! told of (SIGTERM, two seconds, SIGKILL; for a terminal's shell SIGHUP
//! first), with what left those groups but still hangs under them, and goes.
//!
//! The program's `main` begins with [`run_if_asked`].
//!
//! It does not cover:
//!
//! - a child that made itself a daemon: out of the group, and its parent gone
//!   before the app was. Nothing on macOS finds such a one again;
//! - in a terminal, a job the shell put in a group of its own that ignores
//!   the hang-up (`nohup`, `disown`): that is what those are for;
//! - another user's process (`sudo`), which the app couldn't end either;
//! - the warden itself being killed first. The next start of a child notices
//!   and makes another, told of everything that runs; killed in the same
//!   instant as the app, nobody is left to notice.
//!
//! On Linux `PR_SET_PDEATHSIG` looks like the system's own way, and isn't:
//! it fires when the *thread* that started the child ends, a runner's after
//! each burst.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustix::process::Pid;

use super::leader::{Family, Leader};
use super::spawn::Plan;
use super::table::Table;
use crate::process::{Command, Environment, ProcessId, Signal, Stream};

const ARGUMENT: &str = "--overterm-warden";
const GRACE: Duration = Duration::from_secs(2);

/// Call it first thing in `main`: the warden is this same program, started
/// with an argument of its own. So is what launches a detached program
/// ([`hold_launched`](super::Processes::hold_launched)), and what reads on for
/// one that was let go
/// ([`let_go_when_quitting`](crate::process::Run::let_go_when_quitting)). None
/// of them ever returns from here. Any other start goes on at once.
pub fn run_if_asked() {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    if first.as_deref() == Some(OsStr::new(ARGUMENT)) {
        watch(io::stdin().lock());
        std::process::exit(0);
    }
    if first.as_deref() == Some(OsStr::new(super::launcher::ARGUMENT)) {
        std::process::exit(super::launcher::launch(arguments));
    }
    if first.as_deref() == Some(OsStr::new(super::reader::ARGUMENT)) {
        super::reader::read_on();
        std::process::exit(0);
    }
}

/// Who ends the children if the app is killed.
#[derive(Debug, Clone)]
pub enum Guard {
    /// This program, whose `main` calls [`run_if_asked`].
    ThisProgram,
    /// Another that does.
    Program(PathBuf),
    /// Nobody. For tests of other crates, whose program isn't theirs to
    /// write: killed, they leave what they started.
    Nobody,
}

/// One message to the warden: eight bytes, so written whole or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Record {
    kind: Kind,
    pid: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Child = 1,
    Terminal = 2,
    Gone = 3,
}

impl Kind {
    /// The signal such a one is asked to end with.
    pub(crate) fn goodbye(self) -> Signal {
        if self == Self::Terminal { Signal::HangUp } else { Signal::Terminate }
    }
}

impl Record {
    pub(crate) fn new(kind: Kind) -> Self {
        Self { kind, pid: 0 }
    }

    /// For a child to fill in between its fork and its exec.
    pub(crate) fn of(self, pid: i32) -> Self {
        Self { pid: pid.cast_unsigned(), ..self }
    }

    pub(crate) fn bytes(self) -> [u8; 8] {
        let pid = self.pid.to_ne_bytes();
        [self.kind as u8, 0, 0, 0, pid[0], pid[1], pid[2], pid[3]]
    }

    fn read(bytes: [u8; 8]) -> Option<Self> {
        let kind = match bytes[0] {
            1 => Kind::Child,
            2 => Kind::Terminal,
            3 => Kind::Gone,
            _ => return None,
        };
        Some(Self { kind, pid: u32::from_ne_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) })
    }
}

/// The app's side of it.
pub(crate) struct Warden {
    program: PathBuf,
    now: Mutex<Option<Running>>,
}

struct Running {
    leader: Leader,
    pipe: File,
}

impl Warden {
    pub(crate) fn new(guard: Guard) -> io::Result<Option<Self>> {
        let program = match guard {
            Guard::Nobody => return Ok(None),
            Guard::Program(program) => program,
            // The program as it is, even once an update has put another in
            // its place.
            #[cfg(target_os = "linux")]
            Guard::ThisProgram => PathBuf::from("/proc/self/exe"),
            #[cfg(not(target_os = "linux"))]
            Guard::ThisProgram => std::env::current_exe()?,
        };
        let warden = Self { program, now: Mutex::new(None) };
        warden.with(std::iter::empty, |_| Ok(()))?;
        Ok(Some(warden))
    }

    /// The app's program, or what stands for it.
    pub(crate) fn program(&self) -> &std::path::Path {
        &self.program
    }

    /// Does `work` with the warden's pipe, the warden there: started again if
    /// it was killed, and told of `known`.
    pub(crate) fn with<T, K: Iterator<Item = (Kind, u32)>>(
        &self,
        known: impl FnOnce() -> K,
        work: impl FnOnce(RawFd) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if now.as_ref().is_none_or(|running| running.leader.exit().is_some()) {
            if let Some(dead) = now.take() {
                dead.leader.collect();
            }
            let running = start(&self.program)?;
            for (kind, pid) in known() {
                tell(&running.pipe, Record { kind, pid })?;
            }
            *now = Some(running);
        }
        let Some(running) = now.as_ref() else { return Err(io::Error::other("no warden")) };
        work(running.pipe.as_raw_fd())
    }

    pub(crate) fn tell(&self, kind: Kind, pid: u32) {
        let now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(running) = now.as_ref() {
            // One that is gone is made again at the next start, and told.
            let _ = tell(&running.pipe, Record { kind, pid });
        }
    }
}

impl Drop for Warden {
    fn drop(&mut self) {
        let now = self.now.get_mut().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(Running { leader, pipe }) = now {
            // The end it waits for, with nothing left to end.
            drop(pipe);
            if leader.wait(Some(GRACE)).is_none() {
                let _ = leader.signal(Signal::Kill);
                leader.wait(Some(GRACE));
            }
            leader.collect();
        }
    }
}

fn tell(mut pipe: &File, record: Record) -> io::Result<()> {
    io::Write::write_all(&mut pipe, &record.bytes())
}

/// The same with the pipe's bare number, as [`Warden::with`] lends it.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "a descriptor lent by its owner, for the call")]
pub(crate) fn tell_raw(pipe: RawFd, record: Record) -> io::Result<()> {
    // SAFETY: the warden's lock is held around the call, and the pipe with it.
    let pipe = unsafe { std::os::fd::BorrowedFd::borrow_raw(pipe) };
    // Eight bytes to a pipe go whole.
    rustix::io::retry_on_intr(|| rustix::io::write(pipe, &record.bytes()))?;
    Ok(())
}

fn start(program: &std::path::Path) -> io::Result<Running> {
    let (reader, writer) = io::pipe()?;
    // Its folder is the root: it holds no volume. Its environment is empty:
    // it lives as long as the app and has no use for what is in it.
    let command = Command::new(program, Environment::empty())
        .arg(ARGUMENT)
        .directory("/")
        .stdin(Stream::File(OwnedFd::from(reader).into()));
    Ok(Running { leader: start_apart(command)?, pipe: OwnedFd::from(writer).into() })
}

/// Starts what is there for after the app, in a session of its own: Ctrl-C in
/// the terminal the app was started from reaches every process of its group.
pub(super) fn start_apart(command: Command) -> io::Result<Leader> {
    let plan = Plan::new(command).map_err(io::Error::other)?.in_a_session();
    #[cfg(target_os = "macos")]
    let pid: Pid = plan.posix_spawn(false)?;
    #[cfg(not(target_os = "macos"))]
    let (pid, _): (Pid, _) = plan.fork(None, false)?;
    Ok(Leader::new(pid))
}

/// The warden's whole life.
fn watch(mut app: impl Read) {
    ignore_signals();
    let mut known: Vec<(Kind, ProcessId)> = Vec::new();
    let mut bytes = [0; 8];
    while app.read_exact(&mut bytes).is_ok() {
        let Some(record) = Record::read(bytes) else { continue };
        known.retain(|(_, id)| id.pid != record.pid);
        // Not there: it ended before this was read, and its end is on the way.
        if record.kind != Kind::Gone
            && let Some(id) = ProcessId::of(record.pid)
        {
            known.push((record.kind, id));
        }
    }
    if known.is_empty() {
        return;
    }
    // Every family found before the first signal: what is under a process is
    // known only while it lives.
    let table = Table::read();
    let families: Vec<(Kind, Family)> =
        known.iter().filter_map(|(kind, id)| Some((*kind, family(*kind, *id, &table)?))).collect();
    for (kind, family) in &families {
        family.signal_as_stranger(kind.goodbye());
        // A suspended one hears nothing until it goes on.
        family.signal_as_stranger(Signal::Continue);
    }
    let deadline = Instant::now() + GRACE;
    while Instant::now() < deadline && !families.iter().all(|(_, family)| family.is_gone()) {
        std::thread::sleep(Duration::from_millis(20));
    }
    for (_, family) in &families {
        family.signal_as_stranger(Signal::Kill);
    }
}

/// Who ends with `leader`. A terminal's jobs are the shell's to hang up, as
/// in every terminal: what `nohup` started is meant to stay.
pub(crate) fn family(kind: Kind, leader: ProcessId, table: &Table) -> Option<Family> {
    match kind {
        Kind::Terminal => Family::of_a_shell(leader),
        Kind::Child | Kind::Gone => Family::of(leader, table),
    }
}

/// It ends when the app does, not when a session is closed around it.
#[allow(unsafe_code, reason = "setting a signal's disposition")]
fn ignore_signals() {
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGPIPE] {
        // SAFETY: SIG_IGN is a disposition the system has; no handler runs.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_read_back() {
        for kind in [Kind::Child, Kind::Terminal, Kind::Gone] {
            let record = Record::new(kind).of(4711);
            assert_eq!(Record::read(record.bytes()), Some(record));
        }
        assert_eq!(Record::read([9; 8]), None);
    }

    /// A number whose process is gone, or is another's, is signalled by nobody.
    #[test]
    fn a_warden_told_of_nothing_that_lives_ends_quietly() {
        let mut said = Vec::new();
        said.extend(Record::new(Kind::Child).of(i32::MAX).bytes());
        said.extend(Record::new(Kind::Gone).of(i32::MAX).bytes());
        watch(io::Cursor::new(said));
    }
}
