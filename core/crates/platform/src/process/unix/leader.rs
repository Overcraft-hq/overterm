//! One child: the leader of its group.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::{
    Pid, Signal as Number, WaitId, WaitIdOptions, kill_process, kill_process_group, waitid,
};

use super::table::{self, Table};
use crate::process::{Exit, ProcessId, Signal};

#[derive(Default)]
struct State {
    exit: Option<Exit>,
    /// Collected: from here its number may be another's.
    collected: bool,
}

/// A child of this process, from its start until it is collected. Its number
/// is its own for as long: a zombie holds it, and the group's with it. So the
/// group is only ever signalled before it is collected, under the lock.
pub(crate) struct Leader {
    pub(crate) id: ProcessId,
    pid: Pid,
    state: Mutex<State>,
    /// Told to end because the app is quitting.
    pub(crate) quitting: AtomicBool,
    /// When its group was first asked to end.
    asked: OnceLock<Instant>,
}

impl Leader {
    /// `pid` is a child just started, nobody else's to collect.
    pub(crate) fn new(pid: Pid) -> Self {
        let number = pid.as_raw_nonzero().get().cast_unsigned();
        // Not collected yet, so it is there to be looked at, exited or not.
        let id = table::look(number)
            .map_or(ProcessId { pid: number, start: 0, boot: 0 }, |entry| entry.id);
        let quitting = AtomicBool::new(false);
        Self { id, pid, state: Mutex::default(), quitting, asked: OnceLock::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How it ended, if it has. It stays uncollected.
    pub(crate) fn exit(&self) -> Option<Exit> {
        let mut state = self.state();
        self.look(&mut state);
        state.exit
    }

    fn look(&self, state: &mut State) {
        if state.exit.is_some() {
            return;
        }
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
        loop {
            match waitid(WaitId::Pid(self.pid), options) {
                Ok(Some(status)) => {
                    state.exit = match (status.exit_status(), status.terminating_signal()) {
                        (Some(code), _) => Some(Exit::Code(code & 0xff)),
                        (None, Some(signal)) => Some(Exit::Signal(signal)),
                        // macOS tells of one that is only suspended too, unasked.
                        (None, None) => None,
                    };
                }
                Ok(None) => {}
                Err(rustix::io::Errno::INTR) => continue,
                // Collected behind our back (a `wait()` for any child
                // elsewhere in the app): its number is no longer its own.
                Err(_) => *state = State { exit: Some(Exit::Unknown), collected: true },
            }
            return;
        }
    }

    /// Waits for its exit, at most `most`.
    pub(crate) fn wait(&self, most: Option<Duration>) -> Option<Exit> {
        let deadline = most.map(|most| Instant::now() + most);
        let watch = ExitWatch::new(self);
        loop {
            if let Some(exit) = self.exit() {
                return Some(exit);
            }
            let left = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
            if left.is_some_and(|left| left.is_zero()) {
                return None;
            }
            watch.wait(left);
        }
    }

    /// Asks its group to end, once: a cancel and a quit may come together, and
    /// at a second interrupt Terraform gives up without tidying.
    pub(crate) fn ask(&self, signal: Signal) -> io::Result<()> {
        if self.asked.set(Instant::now()).is_err() { Ok(()) } else { self.signal(signal) }
    }

    /// Asks its group once more, whoever has: a person insists. Nobody else asks
    /// after that.
    pub(crate) fn insist(&self, signal: Signal) -> io::Result<()> {
        let _ = self.asked.set(Instant::now());
        self.signal(signal)
    }

    pub(crate) fn asked(&self) -> Option<Instant> {
        self.asked.get().copied()
    }

    /// Signals its group. No error when nothing of it is left.
    pub(crate) fn signal(&self, signal: Signal) -> io::Result<()> {
        let state = self.state();
        if state.collected {
            return Ok(());
        }
        self.send(signal)
    }

    fn send(&self, signal: Signal) -> io::Result<()> {
        match kill_process_group(self.pid, number(signal)) {
            // macOS answers EPERM for a group of zombies; and where it is
            // another user's process (`sudo`), it isn't ours to end.
            Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
            Err(rustix::io::Errno::PERM) if self.group_is_gone() => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn group_is_gone(&self) -> bool {
        Table::read().group(self.id.pid).all(|entry| entry.zombie)
    }

    /// Collects it: only once it has exited and its group is dealt with.
    pub(crate) fn collect(&self) {
        let mut state = self.state();
        self.look(&mut state);
        if state.exit.is_some() && !state.collected {
            let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG;
            while matches!(waitid(WaitId::Pid(self.pid), options), Err(rustix::io::Errno::INTR)) {}
            state.collected = true;
        }
    }

    pub(crate) fn is_collected(&self) -> bool {
        self.state().collected
    }

    pub(crate) fn told_to_quit(&self) -> bool {
        self.quitting.load(Ordering::Acquire)
    }
}

/// The leader and what it started, wherever that went: its group, and those
/// under it that left the group.
pub(crate) struct Family {
    group: Pid,
    leader: ProcessId,
    strays: Vec<ProcessId>,
}

impl Family {
    pub(crate) fn of(leader: ProcessId, table: &Table) -> Option<Self> {
        let strays =
            table.descendants(leader).into_iter().filter(|entry| entry.group != leader.pid);
        Some(Self {
            group: Pid::from_raw(leader.pid.cast_signed())?,
            leader,
            strays: strays.map(|entry| entry.id).collect(),
        })
    }

    /// A terminal's shell: its group alone.
    pub(crate) fn of_a_shell(leader: ProcessId) -> Option<Self> {
        Some(Self { group: Pid::from_raw(leader.pid.cast_signed())?, leader, strays: Vec::new() })
    }

    /// Those that left the group, each only while it is still that process.
    pub(crate) fn signal_strays(&self, signal: Signal) {
        for stray in self.strays.iter().filter(|stray| stray.is_running()) {
            if let Some(pid) = Pid::from_raw(stray.pid.cast_signed()) {
                // Gone meanwhile, or not ours to end.
                let _ = kill_process(pid, number(signal));
            }
        }
    }

    /// The group, by a process that isn't its leader's parent (the warden):
    /// only while the leader is there or no process has its number. A number
    /// isn't given out while a group of that number has a member.
    pub(crate) fn signal_as_stranger(&self, signal: Signal) {
        let ours = table::look(self.leader.pid).is_none_or(|entry| entry.id == self.leader);
        if ours {
            let _ = kill_process_group(self.group, number(signal));
        }
        self.signal_strays(signal);
    }

    pub(crate) fn is_gone(&self) -> bool {
        self.strays.iter().all(|stray| !stray.is_running())
            && Table::read()
                .group(self.leader.pid)
                .all(|entry| entry.zombie || entry.id.start < self.leader.start)
    }
}

pub(crate) fn number(signal: Signal) -> Number {
    match signal {
        Signal::Interrupt => Number::INT,
        Signal::Terminate => Number::TERM,
        Signal::Kill => Number::KILL,
        Signal::HangUp => Number::HUP,
        Signal::Suspend => Number::STOP,
        Signal::Continue => Number::CONT,
    }
}

/// A descriptor that can be read once a child has exited: a pidfd on Linux, a
/// kqueue on macOS. Without one (a kernel older than 5.3, no descriptor left)
/// the exit is asked for every 20 ms.
pub(crate) struct ExitWatch(Option<OwnedFd>);

impl ExitWatch {
    const ASK: Duration = Duration::from_millis(20);

    #[cfg(target_os = "linux")]
    pub(crate) fn new(leader: &Leader) -> Self {
        // Under the lock: the number is still its own.
        let state = leader.state();
        if state.collected {
            return Self(None);
        }
        Self(rustix::process::pidfd_open(leader.pid, rustix::process::PidfdFlags::empty()).ok())
    }

    #[cfg(target_os = "macos")]
    #[allow(unsafe_code, reason = "a kqueue's events may carry descriptors")]
    pub(crate) fn new(leader: &Leader) -> Self {
        use rustix::event::kqueue::{
            Event, EventFilter, EventFlags, ProcessEvents, kevent, kqueue,
        };
        let state = leader.state();
        if state.collected {
            return Self(None);
        }
        let filter = EventFilter::Proc { pid: leader.pid, flags: ProcessEvents::EXIT };
        let event = Event::new(filter, EventFlags::ADD, std::ptr::null_mut());
        let watch = kqueue().and_then(|queue| {
            // SAFETY: the event names a process, no descriptor.
            unsafe { kevent(&queue, &[event], &mut [] as &mut [Event], None) }?;
            Ok(queue)
        });
        // One that has exited already can't be watched: found by asking.
        Self(watch.ok())
    }

    pub(crate) fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.0.as_ref().map(AsFd::as_fd)
    }

    /// How long a wait may be, given how long the caller would wait.
    pub(crate) fn at_most(&self, left: Option<Duration>) -> Option<Duration> {
        if self.0.is_some() {
            left
        } else {
            Some(left.map_or(Self::ASK, |left| left.min(Self::ASK)))
        }
    }

    fn wait(&self, left: Option<Duration>) {
        let left = self.at_most(left);
        let mut watched: Vec<PollFd<'_>> = self
            .descriptor()
            .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN))
            .into_iter()
            .collect();
        poll_for(&mut watched, left);
    }
}

/// Polls; an interrupted or failed poll is a wake like any other, since every
/// caller looks again.
pub(crate) fn poll_for(watched: &mut [PollFd<'_>], left: Option<Duration>) -> bool {
    let left = left.map(|left| Timespec {
        tv_sec: left.as_secs().min(86_400).cast_signed(),
        tv_nsec: left.subsec_nanos().into(),
    });
    poll(watched, left.as_ref()).is_ok_and(|ready| ready > 0)
}
