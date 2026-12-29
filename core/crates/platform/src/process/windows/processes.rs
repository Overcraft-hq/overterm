//! [`Processes`]: every child of the app, known until it is gone.

use std::fmt;
use std::io;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::child::Child;
use super::console::Console;
use super::detached::Held;
use super::job::Job;
use super::launcher;
use super::leader::Leader;
use super::pty::Pty;
use super::reader;
use super::spawn::{How, Plan, start_error};
use super::warden::{Guard, Presser};
use super::windowed::{self, Left};
use crate::process::{
    Cancel, Command, Environment, Finished, ProcessError, ProcessId, PtySize, Run, Signal,
};
use crate::win32::{raw, wait_for};

/// How often a wait for several processes looks again.
const LOOK: Duration = Duration::from_millis(10);

const NO_CONSOLE: &str = "it has no console to press Ctrl-Break in";

/// The app's children. One is made at the app's start and cloned to whoever
/// starts programs; clones are the same one. All of it blocks for as long as
/// it says, so none of it belongs on the interface's thread but
/// [`spawn`](Self::spawn) and the closes, which are a few milliseconds.
#[derive(Clone)]
pub struct Processes(pub(super) Arc<Inner>);

pub(super) struct Inner {
    presser: Presser,
    live: Mutex<Live>,
}

#[derive(Default)]
struct Live {
    quitting: bool,
    children: Vec<Arc<Member>>,
}

/// How a child ends with the app.
pub(super) struct Ending {
    /// What it is asked with.
    pub(super) stop: Signal,
    /// Quitting waits for it before it asks: it writes, or holds a lock.
    pub(super) patient: bool,
    /// It isn't killed but let go, and these are read on by another.
    pub(super) let_go: Option<[OwnedHandle; 2]>,
}

impl Ending {
    pub(super) fn by(stop: Signal) -> Self {
        Self { stop, patient: false, let_go: None }
    }
}

/// A child that ends with the app.
pub(super) struct Member {
    pub(super) leader: Leader,
    purpose: Option<String>,
    pub(super) ending: Ending,
    /// Once it was let go.
    pub(super) is_let_go: Cancel,
    /// Its terminal, if it has one.
    pub(super) console: Option<Arc<Console>>,
}

impl Processes {
    /// `guard` says who presses Ctrl-Break (see [`warden`](super::warden)).
    ///
    /// It also turns Ctrl-C on again for this process, if whoever started it
    /// had turned it off: every child is started as this one is, and a shell
    /// in a pane would hear no Ctrl-C.
    pub fn new(guard: Guard) -> Result<Self, ProcessError> {
        let presser = Presser::new(guard).map_err(ProcessError::io("find the app's program"))?;
        super::console::hear_ctrl_c();
        Ok(Self(Arc::new(Inner { presser, live: Mutex::default() })))
    }

    /// Runs a program to its end, on this thread. [`Runner`](crate::process::Runner)
    /// does it on others.
    ///
    /// An `Err` means it never ran; however it ended, that is a [`Finished`].
    pub fn run(&self, run: Run, cancel: &Cancel) -> Result<Finished, ProcessError> {
        super::run::run(&self.0, run, cancel)
    }

    /// Starts a program and answers at once. It has no window; one whose
    /// purpose is a window shows it all the same.
    pub fn spawn(&self, command: Command) -> Result<Child, ProcessError> {
        Child::start(&self.0, command)
    }

    /// Opens a `ConPTY` of `size` and starts `command` on it. The command's
    /// own streams are replaced.
    pub fn open_pty(&self, command: Command, size: PtySize) -> Result<Pty, ProcessError> {
        Pty::open(&self.0, command, size)
    }

    /// Starts what must outlive the app, and holds it back before its first
    /// instruction: whoever will look for it later writes down its
    /// [`Held::id`], and only then lets it go. If the app dies in between, it
    /// never runs.
    ///
    /// Where the app itself was started inside a job that lets nobody leave,
    /// it ends with that job: [`Held::outlives_the_app`].
    pub fn hold_detached(&self, command: Command) -> Result<Held, ProcessError> {
        Held::start(&self.0, command)
    }

    /// Whether what is started so goes on however the app goes, for whoever has to
    /// say it before there is a [`Held`]. Where this app is in somebody's job, it is
    /// tried with a start that is never let go.
    pub fn can_outlive_the_app(&self) -> bool {
        if !super::job::is_this_in_any() {
            return true;
        }
        let Ok(program) = std::env::current_exe() else { return false };
        let held = self.hold_detached(Command::new(program, Environment::inherited()));
        held.is_ok_and(|held| held.outlives_the_app())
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
    /// Killed alone, it leaves no file and the program running, which nobody
    /// finds again by the launcher's id. [`Signal::Kill`] ends both, and there
    /// is no file either.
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
    /// the app has running, found again by the program's [`Held::id`]. An
    /// interrupt is Ctrl-Break in its console, heard by the program and all it
    /// started there; it can only be asked while the program itself runs, and
    /// a [launched](Self::hold_launched) one only from the same logon.
    /// [`Signal::Kill`] ends each process of its
    /// [`session`](ProcessId::session). `false` when it has ended.
    ///
    /// Of another process than such a one its whole console may hear it.
    pub fn signal_session(&self, id: &ProcessId, signal: Signal) -> io::Result<bool> {
        self.0.signal_session(id, signal)
    }

    /// Ends every child, and lets no other start. Each is asked first
    /// (Ctrl-Break, a closed console for a terminal), the
    /// [`uncancellable`](Run::uncancellable) runs only once `grace` has
    /// passed; what is left at the end of `grace`, or can't be asked, is
    /// killed. Blocks until all are gone: `grace` at most, and half a second
    /// more where a run was waited for. A program made for windows that was
    /// started in a terminal stays, as when that is
    /// [closed](Pty::hang_up).
    ///
    /// Two kinds aren't ended: what is detached, and at the end of that time a
    /// run that is then to be [let go](Run::let_go_when_quitting), asked or not.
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
        console: Option<Arc<Console>>,
        ending: Ending,
    ) -> Result<Arc<Member>, ProcessError> {
        let (program, folder) = (command.program.clone(), command.directory.clone());
        let purpose = command.purpose.clone();
        let failed = |error| start_error(&program, folder.as_deref(), error);
        let confined = command.confined;
        if confined.is_some() && console.is_some() {
            return Err(ProcessError::Refused("a confined program has no terminal"));
        }
        if console.is_some() && (command.lent.is_some() || !command.kept.is_empty()) {
            return Err(ProcessError::Refused("a program in a terminal keeps no file open"));
        }
        if ending.let_go.is_some() && (confined.is_some() || command.lent.is_some()) {
            return Err(ProcessError::Refused("it would leave something that nobody deletes"));
        }
        let (plan, how) = match &console {
            None => (Plan::new(command)?, How::Beside),
            Some(console) => {
                let environment = &command.environment;
                let folder = command.directory.as_deref();
                let plan =
                    Plan::on_a_terminal(&command.program, &command.arguments, environment, folder)?;
                let Some(console) = console.raw() else { return Err(ProcessError::Quitting) };
                (plan, How::On(console))
            }
        };
        // Held from the look at `quitting` to the child's place in the list:
        // a shutdown sees either no start or the child.
        let mut live = self.live();
        if live.quitting {
            return Err(ProcessError::Quitting);
        }
        let job = confined.map_or_else(Job::new, Job::confined);
        let job = job.map_err(ProcessError::io("make a job for a program"))?;
        let (started, _) = plan.start(how, &job).map_err(failed)?;
        let leader = Leader::new(started, job);
        let member =
            Arc::new(Member { leader, purpose, ending, is_let_go: Cancel::new(), console });
        live.children.push(member.clone());
        Ok(member)
    }

    /// Lets go of a member whose job has been dealt with.
    pub(super) fn forget(&self, member: &Arc<Member>) {
        self.live().children.retain(|other| !Arc::ptr_eq(other, member));
    }

    /// The app's program, which presses keys, and launches what is to outlive
    /// it.
    pub(super) fn program(&self) -> Option<&Path> {
        self.presser.program()
    }

    pub(super) fn is_quitting(&self) -> bool {
        self.live().quitting
    }

    /// Sends `signal` to a member's whole group.
    pub(super) fn signal(&self, member: &Member, signal: Signal) -> io::Result<()> {
        match &member.console {
            Some(console) => match signal {
                Signal::Kill => member.kill(),
                Signal::HangUp => {
                    console.close_beside();
                    Ok(())
                }
                _ => Err(unsupported(
                    signal
                        .unavailable()
                        .unwrap_or("what runs in a terminal is interrupted by typing Ctrl-C"),
                )),
            },
            None => self.press(&member.leader, signal),
        }
    }

    /// The same for one that is in no terminal.
    pub(super) fn press(&self, leader: &Leader, signal: Signal) -> io::Result<()> {
        if let Some(why) = signal.unavailable() {
            return Err(unsupported(why));
        }
        match signal {
            Signal::Kill => leader.kill(),
            Signal::HangUp => Err(unsupported("it has no terminal to hang up")),
            // Asked again after: it may have ended meanwhile.
            _ if leader.exit().is_some()
                || self.presser.press(&[leader.id.pid])
                || leader.exit().is_some() =>
            {
                Ok(())
            }
            _ => Err(unsupported(NO_CONSOLE)),
        }
    }

    fn signal_session(&self, id: &ProcessId, signal: Signal) -> io::Result<bool> {
        if let Some(why) = signal.unavailable() {
            return Err(unsupported(why));
        }
        match signal {
            Signal::Kill => Ok(id.kill_session()),
            Signal::HangUp => Err(unsupported("it has no terminal to hang up")),
            _ => {
                // Open while the key is pressed: the number stays its own.
                let Some(process) = id.open() else { return Ok(false) };
                if launcher::interrupt(id) || self.presser.press(&[id.pid]) {
                    return Ok(true);
                }
                if wait_for(&[raw(&process)], Some(Duration::ZERO)).is_some() {
                    return Ok(false);
                }
                Err(unsupported(NO_CONSOLE))
            }
        }
    }

    /// Ends a member and everything it started. Blocks for `grace` at most,
    /// and until the killed are gone.
    pub(super) fn end(&self, member: &Arc<Member>, first: Signal, grace: Duration) {
        let wait = |most: Duration| {
            let deadline = Instant::now() + most;
            while !member.is_gone() && Instant::now() < deadline {
                member.drain();
                std::thread::sleep(LOOK);
            }
        };
        if !member.is_gone() {
            // Who can't be asked needs no time to answer.
            if !grace.is_zero() && self.signal(member, first).is_ok() {
                wait(grace);
            }
            if !member.is_gone() {
                let _ = member.kill();
                wait(Duration::from_secs(1));
            }
        }
        member.close_console();
        member.let_windowed_go();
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
        let wait = |most: Duration, members: &[&Arc<Member>]| {
            let deadline = Instant::now() + most;
            while Instant::now() < deadline && !members.iter().all(|member| member.is_gone()) {
                members.iter().for_each(|member| member.drain());
                std::thread::sleep(LOOK);
            }
        };
        // All that can be asked with one press, and whether they were.
        let ask = |members: &[&Arc<Member>]| {
            let mut asked = Vec::new();
            for member in members {
                member.leader.quitting.store(true, Ordering::Release);
                if let Some(console) = &member.console {
                    console.close_beside();
                } else if member.leader.exit().is_none() && member.leader.is_to_be_asked() {
                    asked.push(member);
                }
            }
            let to_press: Vec<_> = asked.iter().map(|member| member.leader.id.pid).collect();
            // Who can't be asked needs no time to answer. One of several that
            // has no console has the others' time.
            if !to_press.is_empty() && !self.presser.press(&to_press) {
                for member in asked.iter().filter(|member| member.ending.let_go.is_none()) {
                    let _ = member.kill();
                }
            }
        };
        let begun = Instant::now();
        let (patient, others): (Vec<_>, Vec<_>) =
            members.iter().partition(|one| one.ending.patient);
        ask(&others);
        let all: Vec<_> = members.iter().collect();
        wait(grace.saturating_sub(begun.elapsed()), &all);
        let late: Vec<_> =
            patient.into_iter().filter(|member| member.leader.exit().is_none()).collect();
        if !late.is_empty() {
            ask(&late);
            wait(Duration::from_millis(500), &all);
        }
        let rest: Vec<_> = all.into_iter().filter(|member| !self.lets_go(member)).collect();
        for member in rest.iter().filter(|member| !member.is_gone()) {
            let _ = member.kill();
        }
        wait(Duration::from_secs(1), &rest);
        for member in rest {
            member.close_console();
            member.let_windowed_go();
            self.forget(member);
        }
    }
}

impl Inner {
    /// Lets a run go that is to be, and still runs. False for any other.
    fn lets_go(&self, member: &Arc<Member>) -> bool {
        let Some(pipes) = &member.ending.let_go else { return false };
        // One that couldn't be is ended as its job closes, now rather than then.
        if member.leader.exit().is_some() || member.leader.job.let_go().is_err() {
            return false;
        }
        // Without who reads on it may end at its next word, which is no worse
        // for it than being killed now.
        if let Some(app) = self.program() {
            let _ = reader::start(app, pipes);
        }
        member.is_let_go.cancel();
        self.forget(member);
        true
    }
}

fn unsupported(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, why)
}

impl Drop for Inner {
    fn drop(&mut self) {
        // Whatever holds a child holds this: there is none left to end here,
        // but the ones a panic leaked.
        self.shutdown(Duration::from_millis(500));
    }
}

impl Member {
    /// Reads away what its terminal still holds once nobody else does: the
    /// console waits for its last words to be read before it goes.
    fn drain(&self) {
        if let Some(console) = &self.console {
            console.drain();
        }
    }

    /// Ends it and everything it started, but for what stays when a terminal
    /// closes. No error when nothing is left.
    fn kill(&self) -> io::Result<()> {
        match self.console {
            Some(_) => windowed::end_others(&self.leader.job),
            None => self.leader.kill(),
        }
    }

    /// Whether all that [`kill`](Self::kill) ends has ended.
    fn is_gone(&self) -> bool {
        self.leader.exit().is_some()
            && (self.leader.job.is_empty()
                || self.console.is_some() && Left::of(&self.leader.job).is_windows_alone())
    }

    /// What is still in a terminal's job by now stays there without it.
    fn let_windowed_go(&self) {
        if self.console.is_some() && !self.leader.job.is_empty() {
            let _ = self.leader.job.let_go();
        }
    }

    fn close_console(&self) {
        if let Some(console) = &self.console {
            console.close_beside();
        }
    }
}

/// Whether nobody had set `flag` yet.
pub(super) fn first_time(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::AcqRel)
}
