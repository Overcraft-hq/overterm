//! [`Processes`]: every child of the app, known until it is gone.

use std::fmt;
use std::io;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustix::process::Pid;

use super::child::Child;
use super::detached::Held;
use super::leader::{Family, Leader};
use super::pty::Pty;
use super::reader;
use super::spawn::{Plan, start_error};
use super::table::Table;
use super::warden::{Guard, Kind, Record, Warden, family};
use crate::process::{Cancel, Command, Finished, ProcessError, ProcessId, PtySize, Run, Signal};

/// How often a wait for several processes looks again.
const LOOK: Duration = Duration::from_millis(10);

/// The app's children. One is made at the app's start and cloned to whoever
/// starts programs; clones are the same one. All of it blocks for as long as
/// it says, so none of it belongs on the interface's thread but
/// [`spawn`](Self::spawn) and the closes, which are a millisecond or two.
#[derive(Clone)]
pub struct Processes(pub(super) Arc<Inner>);

pub(super) struct Inner {
    warden: Option<Warden>,
    live: Mutex<Live>,
}

#[derive(Default)]
struct Live {
    quitting: bool,
    children: Vec<Arc<Member>>,
    /// Detached ones let go of: collected as they end, never ended.
    detached: Vec<Arc<Leader>>,
}

/// How a child ends with the app.
pub(super) struct Ending {
    /// What it is asked with.
    pub(super) stop: Signal,
    /// Quitting waits for it before it asks: it writes, or holds a lock.
    pub(super) patient: bool,
    /// It isn't killed but let go, and these are read on by another.
    pub(super) let_go: Option<[OwnedFd; 2]>,
}

impl Ending {
    pub(super) fn by(stop: Signal) -> Self {
        Self { stop, patient: false, let_go: None }
    }
}

/// A child that ends with the app.
pub(super) struct Member {
    pub(super) leader: Arc<Leader>,
    pub(super) kind: Kind,
    purpose: Option<String>,
    ending: Ending,
    /// Once it was let go.
    pub(super) is_let_go: Cancel,
    /// Our side of its terminal, if it has one; it never blocks.
    terminal: Option<Arc<OwnedFd>>,
    forgotten: AtomicBool,
}

impl Processes {
    /// Starts the warden (see [`warden`](super::warden)). Before the app has
    /// much memory and before its first child.
    pub fn new(guard: Guard) -> Result<Self, ProcessError> {
        let warden = Warden::new(guard).map_err(ProcessError::io("start the warden"))?;
        Ok(Self(Arc::new(Inner { warden, live: Mutex::default() })))
    }

    /// Runs a program to its end, on this thread. [`Runner`](crate::process::Runner)
    /// does it on others.
    ///
    /// An `Err` means it never ran; however it ended, that is a [`Finished`].
    pub fn run(&self, run: Run, cancel: &Cancel) -> Result<Finished, ProcessError> {
        super::run::run(&self.0, run, cancel)
    }

    /// Starts a program and answers at once.
    pub fn spawn(&self, command: Command) -> Result<Child, ProcessError> {
        Child::start(&self.0, command)
    }

    /// Opens a pty of `size` and starts `command` on it, in a session of its
    /// own whose terminal it is. The command's own streams are replaced.
    pub fn open_pty(&self, command: Command, size: PtySize) -> Result<Pty, ProcessError> {
        Pty::open(&self.0, command, size)
    }

    /// Starts what must outlive the app, in a session of its own, and holds
    /// it back before it becomes its program: whoever will look for it later
    /// writes down its [`Held::id`], and only then lets it go. If the app
    /// dies in between, it never runs.
    ///
    /// Its streams are files or nothing: written to a pipe whose reader died,
    /// it would die too.
    pub fn hold_detached(&self, command: Command) -> Result<Held, ProcessError> {
        Held::start(&self.0, command)
    }

    /// Whether what is started so goes on however the app goes, for whoever has to
    /// say it before there is a [`Held`]. It does here ([`Held::outlives_the_app`]).
    pub fn can_outlive_the_app(&self) -> bool {
        true
    }

    /// The same with a launcher in front, for a program whose end somebody has
    /// to know who wasn't there: the app's next run finds it in the file
    /// `outcome` ([`Outcome`]), which isn't there yet and whose folder is. The
    /// launcher is this app's own program again
    /// ([`run_if_asked`](super::warden::run_if_asked)), so there has to be a
    /// [`Guard`]. It starts the program, hears every interrupt it hears and
    /// goes on waiting, ends the helpers that the program leaves behind and
    /// writes the file. `helpers` is how their names begin, `""` for all there
    /// is: what else a program leaves somebody has wanted to go on
    /// ([`Outcome::left`]). It says nothing itself: the environment, the folder, the streams
    /// and the rest are the program's, handed on.
    ///
    /// The [`Held::id`] is the launcher's, and so is what [`Detached`] says.
    /// Killed alone, it leaves no file and the program running, which the
    /// launcher's [`session`](ProcessId::session) still names.
    /// [`Signal::Kill`] ends both, and there is no file either.
    ///
    /// [`Outcome`]: crate::process::Outcome
    /// [`Outcome::left`]: crate::process::Outcome::left
    /// [`Detached`]: super::Detached
    pub fn hold_launched(
        &self,
        command: Command,
        outcome: &Path,
        helpers: &str,
    ) -> Result<Held, ProcessError> {
        Held::launch(&self.0, command, outcome, helpers)
    }

    /// Signals what a detached program started here or by an earlier run of
    /// the app has running, found again by the program's [`Held::id`]: each
    /// process of its [`session`](ProcessId::session). `false` when none is
    /// left.
    pub fn signal_session(&self, id: &ProcessId, signal: Signal) -> io::Result<bool> {
        id.signal_session(signal)
    }

    /// Ends every child, and lets no other start. Each is asked first
    /// (SIGTERM, a run's own signal, a hang-up for a terminal), the
    /// [`uncancellable`](Run::uncancellable) runs only once `grace` has
    /// passed; what is left at the end of `grace` is killed. Blocks until all
    /// are gone: `grace` at most, and half a second more where a run was
    /// waited for.
    ///
    /// Two kinds aren't ended: what is detached, and at the end of that time a
    /// run that is then to be [let go](Run::let_go_when_quitting).
    pub fn shutdown(&self, grace: Duration) {
        self.0.shutdown(grace);
    }

    /// Those running now, for a view of what the app itself has started.
    pub fn running(&self) -> Vec<ProcessId> {
        let members = self.0.live().children.clone();
        members
            .iter()
            .filter(|member| member.leader.exit().is_none())
            .map(|member| member.leader.id)
            .collect()
    }

    /// Those of them that were started with a
    /// [purpose](Command::purpose), and it.
    pub fn purposes(&self) -> Vec<(ProcessId, String)> {
        let members = self.0.live().children.clone();
        let running = members.iter().filter(|member| member.leader.exit().is_none());
        running.filter_map(|it| Some((it.leader.id, it.purpose.clone()?))).collect()
    }
}

impl fmt::Debug for Processes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Processes({})", self.0.live().children.len())
    }
}

impl Inner {
    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts `command` as a child that ends with the app.
    pub(super) fn start(
        &self,
        command: Command,
        terminal: Option<Arc<OwnedFd>>,
        ending: Ending,
    ) -> Result<Arc<Member>, ProcessError> {
        let (program, folder) = (command.program.clone(), command.directory.clone());
        let purpose = command.purpose.clone();
        let mut plan = Plan::new(command)?;
        let kind = if terminal.is_some() {
            plan = plan.on_a_terminal();
            Kind::Terminal
        } else {
            Kind::Child
        };
        // Held from the look at `quitting` to the child's place in the list:
        // a shutdown sees either no start or the child.
        let mut live = self.live();
        if live.quitting {
            return Err(ProcessError::Quitting);
        }
        live.detached.retain(|leader| {
            leader.collect();
            !leader.is_collected()
        });
        let pid = match &self.warden {
            None => Self::launch(&plan, None),
            Some(warden) => {
                let known: Vec<(Kind, u32)> = live
                    .children
                    .iter()
                    .filter(|member| !member.leader.is_collected())
                    .map(|member| (member.kind, member.leader.id.pid))
                    .collect();
                warden.with(
                    || known.into_iter(),
                    |pipe| Self::launch(&plan, Some((pipe, Record::new(kind)))),
                )
            }
        };
        let pid = pid.map_err(|error| start_error(&program, folder.as_deref(), error))?;
        let member = Arc::new(Member {
            leader: Arc::new(Leader::new(pid)),
            kind,
            purpose,
            ending,
            is_let_go: Cancel::new(),
            terminal,
            forgotten: AtomicBool::new(false),
        });
        live.children.push(member.clone());
        Ok(member)
    }

    #[cfg(target_os = "linux")]
    fn launch(plan: &Plan, warden: Option<(std::os::fd::RawFd, Record)>) -> io::Result<Pid> {
        Ok(plan.fork(warden, false)?.0)
    }

    /// Suspended until the warden has been told: were the app killed in
    /// between, the system itself hangs up a stopped group that loses its
    /// parent. Not so in a session of its own: that one is forked.
    #[cfg(target_os = "macos")]
    fn launch(plan: &Plan, warden: Option<(std::os::fd::RawFd, Record)>) -> io::Result<Pid> {
        if plan.has_a_session() {
            return Ok(plan.fork(warden, false)?.0);
        }
        let suspended = warden.is_some();
        let pid = plan.posix_spawn(suspended)?;
        if let Some((pipe, record)) = warden {
            let told = super::warden::tell_raw(pipe, record.of(pid.as_raw_nonzero().get()));
            if told.is_err() {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
                super::spawn::collect_failed(pid);
                told?;
            }
        }
        if suspended {
            rustix::process::kill_process(pid, rustix::process::Signal::CONT)?;
        }
        Ok(pid)
    }

    /// Collects a member that has exited and whose group is dealt with. Once:
    /// told a second time, the warden might take it for the number's next owner.
    pub(super) fn forget(&self, member: &Arc<Member>) {
        if member.forgotten.swap(true, Ordering::AcqRel) {
            return;
        }
        // The warden first: once collected, the number may be another's.
        if let Some(warden) = &self.warden {
            warden.tell(Kind::Gone, member.leader.id.pid);
        }
        member.leader.collect();
        let mut live = self.live();
        live.children.retain(|other| !Arc::ptr_eq(other, member));
        if !member.leader.is_collected() {
            // Let go, or killed and stuck in the kernel. Collected later.
            live.detached.push(member.leader.clone());
        }
    }

    /// The app's program, which guards, and launches what is to outlive it.
    pub(super) fn program(&self) -> Option<&Path> {
        self.warden.as_ref().map(Warden::program)
    }

    pub(super) fn let_go(&self, leader: Arc<Leader>) {
        self.live().detached.push(leader);
    }

    pub(super) fn is_quitting(&self) -> bool {
        self.live().quitting
    }

    /// Ends a member and all of its family, and collects it. Blocks for
    /// `grace` at most, and until the killed are gone.
    pub(super) fn end(&self, member: &Arc<Member>, first: Signal, grace: Duration) {
        let family = family(member.kind, member.leader.id, &Table::read());
        let ask = |signal| {
            let _ = member.leader.signal(signal);
            if let Some(family) = &family {
                family.signal_strays(signal);
            }
        };
        ask(first);
        ask(Signal::Continue);
        let is_gone = || {
            member.leader.exit().is_some() && family.as_ref().is_none_or(|family| family.is_gone())
        };
        let wait = |most: Duration| {
            let deadline = Instant::now() + most;
            while !is_gone() && Instant::now() < deadline {
                member.drain();
                std::thread::sleep(LOOK);
            }
        };
        wait(grace);
        if !is_gone() {
            ask(Signal::Kill);
            // Killed is dead within moments, or stuck in the kernel for good
            // (a dead network volume): not waited for then.
            wait(Duration::from_secs(1));
        }
        self.forget(member);
    }

    fn shutdown(&self, grace: Duration) {
        let members = {
            let mut live = self.live();
            live.quitting = true;
            live.children.clone()
        };
        if members.is_empty() {
            return;
        }
        let table = Table::read();
        let mut families: Vec<_> = members
            .iter()
            .map(|member| (member, family(member.kind, member.leader.id, &table)))
            .collect();
        let ask = |member: &Member, family: Option<&Family>| {
            member.leader.quitting.store(true, Ordering::Release);
            let _ = member.leader.ask(member.ending.stop);
            // A suspended one hears nothing until it goes on.
            let _ = member.leader.signal(Signal::Continue);
            if let Some(family) = family {
                family.signal_strays(member.ending.stop);
                family.signal_strays(Signal::Continue);
            }
        };
        let is_gone = |(member, family): &(&Arc<Member>, Option<Family>)| {
            member.leader.exit().is_some() && family.as_ref().is_none_or(|family| family.is_gone())
        };
        let wait = |most: Duration, families: &[(&Arc<Member>, Option<Family>)]| {
            let deadline = Instant::now() + most;
            while Instant::now() < deadline && !families.iter().all(is_gone) {
                members.iter().for_each(|member| member.drain());
                std::thread::sleep(LOOK);
            }
        };
        for (member, family) in families.iter().filter(|(member, _)| !member.ending.patient) {
            ask(member, family.as_ref());
        }
        wait(grace, &families);
        let mut waited_for = false;
        for (member, family) in families.iter().filter(|(member, _)| member.ending.patient) {
            if member.leader.exit().is_none() {
                ask(member, family.as_ref());
                waited_for = true;
            }
        }
        if waited_for {
            wait(Duration::from_millis(500), &families);
        }
        families.retain(|(member, _)| !self.lets_go(member));
        for (member, family) in families.iter().filter(|one| !is_gone(one)) {
            let _ = member.leader.signal(Signal::Kill);
            if let Some(family) = family {
                family.signal_strays(Signal::Kill);
            }
        }
        wait(Duration::from_secs(1), &families);
        for member in &members {
            // A run collects its own; both may.
            if member.leader.exit().is_some() {
                self.forget(member);
            }
        }
    }
}

impl Inner {
    /// Lets a run go that is to be, and still runs. False for any other.
    fn lets_go(&self, member: &Arc<Member>) -> bool {
        let Some(pipes) = &member.ending.let_go else { return false };
        if member.leader.exit().is_some() {
            return false;
        }
        // Who reads on, first. Without one it may end at its next word, which
        // is no worse for it than being killed now.
        if let Some(reader) = self.program().and_then(|app| reader::start(app, pipes).ok()) {
            self.let_go(Arc::new(reader));
        }
        member.is_let_go.cancel();
        self.forget(member);
        true
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // Whatever holds a child holds this: there is none left to end here,
        // but the ones a panic leaked.
        self.shutdown(Duration::from_millis(500));
    }
}

impl Member {
    /// Reads away what its terminal still holds. On macOS a program that ends
    /// waits, unkillable, until its last words were read: when it is ended
    /// nobody else does.
    fn drain(&self) {
        let Some(terminal) = &self.terminal else { return };
        let mut buffer = [0; 4096];
        for _ in 0..256 {
            if !rustix::io::read(terminal, &mut buffer).is_ok_and(|count| count > 0) {
                return;
            }
        }
    }

    pub(super) fn stop(&self) -> Signal {
        self.ending.stop
    }
}
