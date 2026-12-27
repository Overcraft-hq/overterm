//! The one way by which Activity changes a process that it didn't start.
//!
//! A person was shown a process and said yes to something. Until it is done,
//! that process may end and its number be another's, or it may run another
//! program. So the order is always the same:
//!
//! 1. what no answer can change, before anything is read: the first process,
//!    and this one;
//! 2. the process as it is now: that same one still, and this user's alone;
//! 3. where it is: not a program that Overterm started to work with, and in a
//!    test's Overterm one of the test's own;
//! 4. a handle on it, and only then its start and its program again, so that
//!    the handle can't be on whoever came after;
//! 5. the signal, by the handle.
//!
//! Where there is no handle, a single Stop or Interrupt goes by the number,
//! after one more look. Nothing else does.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use crate::agent::Agent;
use crate::command::{Command, Masker, interpreter, is_terraform};
use crate::context::Context;
use crate::process::{Id, Process};
use crate::role::is_shell;
use crate::signal::{Aim, Answer, Priority, Refusal, Signal};
use crate::system::control::{Control, Fault, Pinned};
use crate::system::{Arguments, Wants};
use crate::text::file_name;

/// What Overterm started, as it is now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Started {
    /// What was started in each pane: the person's, with all below it.
    pub panes: HashSet<Id>,
    /// The groups that Overterm's own programs lead. Who is in one is
    /// Overterm's wherever it is by now: what a program started and left, or
    /// one found again after Overterm was started anew.
    pub groups: HashSet<u32>,
}

impl Started {
    pub fn of(context: &Context, groups: HashSet<u32>) -> Self {
        Self { panes: context.panes.iter().filter_map(|pane| pane.root).collect(), groups }
    }
}

/// Whose processes an Overterm may change.
#[derive(Debug, Default)]
enum Reach {
    #[default]
    Persons,
    /// Of a test or a scenario: what it started itself, so that no mistake in
    /// one reaches what the person has running.
    Own(Mutex<HashSet<Id>>),
}

pub struct Signals {
    control: Arc<dyn Control>,
    app: u32,
    started: Box<dyn Fn() -> Started + Send + Sync>,
    reach: Reach,
}

/// Where a process is, seen from Overterm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Pane,
    Helper,
    Elsewhere,
}

/// No tree is this deep, and one read while it changes needn't end.
const DEEPEST: usize = 256;

impl Signals {
    /// No group is this big; one that is is refused rather than looked at in
    /// part.
    const LARGEST_GROUP: usize = 256;

    /// This computer's. `app`: this process. `started` is asked at every
    /// sending. `is_isolated`: a test's Overterm, that changes only what it
    /// started in its panes or [has as its own](Self::own).
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub fn here(
        app: u32,
        started: impl Fn() -> Started + Send + Sync + 'static,
        is_isolated: bool,
    ) -> Self {
        Self::over(crate::system::control(), app, started, is_isolated)
    }

    /// A made-up computer's.
    pub fn made(
        computer: &crate::made::Computer,
        app: u32,
        started: impl Fn() -> Started + Send + Sync + 'static,
        is_isolated: bool,
    ) -> Self {
        Self::over(Arc::new(computer.clone()), app, started, is_isolated)
    }

    fn over(
        control: Arc<dyn Control>,
        app: u32,
        started: impl Fn() -> Started + Send + Sync + 'static,
        is_isolated: bool,
    ) -> Self {
        let reach = if is_isolated { Reach::Own(Mutex::default()) } else { Reach::Persons };
        Self { control, app, started: Box::new(started), reach }
    }

    /// Makes `id` one that this test started. False, and nothing kept, in a
    /// person's Overterm: there it would only loosen what is refused.
    pub fn own(&self, id: Id) -> bool {
        self.owned(|own| own.insert(id)).is_some()
    }

    /// Ends what [`own`](Self::own) began.
    pub fn disown(&self, id: Id) {
        self.owned(|own| own.remove(&id));
    }

    fn owned<T>(&self, change: impl FnOnce(&mut HashSet<Id>) -> T) -> Option<T> {
        match &self.reach {
            Reach::Persons => None,
            Reach::Own(own) => {
                Some(change(&mut own.lock().unwrap_or_else(PoisonError::into_inner)))
            }
        }
    }

    fn is_owned(&self, id: Id) -> bool {
        self.owned(|own| own.contains(&id)) == Some(true)
    }

    /// To one process, that the person was asked about by itself.
    pub fn send(&self, signal: Signal, aim: &Aim) -> Answer {
        self.admit(aim.id).and_then(|_| self.deliver(signal, aim, true)).unwrap_or_else(|no| no)
    }

    /// To each of them, given parents first. All go parents first, so that
    /// none starts anew what was just ended, but a Continue, which goes to
    /// the children first. One that ended or runs another program by now is
    /// told, and the rest are sent to still.
    ///
    /// They are all looked at before the first is sent to: a parent that ends
    /// leaves its children to the system, and then nobody could tell whose
    /// they were.
    pub fn send_to_each(&self, signal: Signal, aims: &[Aim]) -> Vec<(Aim, Answer)> {
        let mut aims = aims.to_vec();
        if signal == Signal::Continue {
            aims.reverse();
        }
        let admitted: Vec<_> = aims.iter().map(|aim| self.admit(aim.id)).collect();
        let answer = |(aim, admitted): (Aim, Result<Process, Answer>)| {
            let sent = admitted.and_then(|_| self.deliver(signal, &aim, false));
            (aim, sent.unwrap_or_else(|no| no))
        };
        aims.into_iter().zip(admitted).map(answer).collect()
    }

    /// Stops the first and then the rest, its tree: they would wait for it, or
    /// be started again by it, if it went on. When it can't be stopped, none
    /// is.
    pub fn suspend(&self, aims: &[Aim]) -> Vec<(Aim, Answer)> {
        let Some((root, tree)) = aims.split_first() else { return Vec::new() };
        // Looked at with the rest, as above.
        let mut answers = self.send_to_each(Signal::Stop, std::slice::from_ref(root));
        if answers.iter().all(|(_, answer)| answer.was_sent()) {
            answers.extend(self.send_to_each(Signal::Stop, tree));
        }
        answers
    }

    /// Asks an app to quit, or ends it, as the Dock does; whatever can't be
    /// asked so gets the signal that comes nearest.
    pub fn quit(&self, aim: &Aim, force: bool) -> Answer {
        self.quit_or(aim, force).unwrap_or_else(|no| no)
    }

    fn quit_or(&self, aim: &Aim, force: bool) -> Result<Answer, Answer> {
        let signal = if force { Signal::Kill } else { Signal::Terminate };
        self.admit(aim.id)?;
        let Some(pinned) = self.control.pin(aim.id.pid) else {
            return self.by_number(signal, aim, !force);
        };
        let process = self.check(aim, &*pinned)?;
        // It is asked by its number, so whoever is asked has to run the same
        // file. Without one, nobody is.
        if let Some(path) = pinned.path().or_else(|| aim.path.clone())
            && self.control.quit(aim.id.pid, &path, force)
        {
            // One that is stopped is asked when it goes on.
            self.go_on(signal, &process, || pinned.send(Signal::Continue));
            return Ok(Answer::Sent { pinned: true });
        }
        self.by_handle(signal, aim, &process, &*pinned)
    }

    pub fn set_priority(&self, priority: Priority, aim: &Aim) -> Answer {
        self.set_priority_or(priority, aim).unwrap_or_else(|no| no)
    }

    fn set_priority_or(&self, priority: Priority, aim: &Aim) -> Result<Answer, Answer> {
        let pid = aim.id.pid;
        self.admit(aim.id)?;
        let Some(pinned) = self.control.pin(pid) else {
            self.read(aim.id)?;
            return Err(Answer::Refused(Refusal::Unpinned));
        };
        let process = self.check(aim, &*pinned)?;
        if matches!(priority, Priority::Nice(nice) if nice <= process.nice) {
            return Err(Answer::Refused(Refusal::NiceDown));
        }
        self.control.set_priority(pid, priority).map_err(|fault| self.failed(fault, None))?;
        // By its number, there is no other way. Whether it was that process
        // is asked once more, so that it can be told.
        self.what_became(aim, &*pinned)?;
        Ok(Answer::Sent { pinned: true })
    }

    /// To a whole group, as Ctrl-C reaches one. The system knows no handle on
    /// a group: so its leader is held, and every member is looked at just
    /// before. One that isn't the leader's own, that the person wasn't shown,
    /// or that no signal to a group may reach, and none gets it.
    pub fn send_to_group(&self, signal: Signal, leader: &Aim, shown: &HashSet<Id>) -> Answer {
        self.to_group(signal, leader, Some(shown)).unwrap_or_else(|no| no)
    }

    /// A terraform write's Interrupt, whose providers are in its group: to all
    /// of them, whoever joined.
    pub fn interrupt_group(&self, leader: &Aim) -> Answer {
        self.to_group(Signal::Interrupt, leader, None).unwrap_or_else(|no| no)
    }

    fn to_group(
        &self,
        signal: Signal,
        aim: &Aim,
        shown: Option<&HashSet<Id>>,
    ) -> Result<Answer, Answer> {
        let group = aim.id.pid;
        let refused = |why| Err(Answer::Refused(why));
        let process = self.admit(aim.id)?;
        if process.group != group {
            return refused(Refusal::Group);
        }
        let own = self.control.process(self.app).map(|app| app.group);
        if self.control.own_group() == Some(group) || own == Some(group) {
            return refused(Refusal::Overterm);
        }
        let Some(pinned) = self.control.pin(group) else { return refused(Refusal::Unpinned) };
        if self.check(aim, &*pinned)?.group != group {
            return refused(Refusal::Group);
        }
        let Some(all) = self.control.processes() else {
            return Err(Answer::Failed(0));
        };
        let members: Vec<Process> = all
            .into_iter()
            .map(|listed| listed.process)
            .filter(|process| process.group == group && !process.is_zombie())
            .take(Self::LARGEST_GROUP + 1)
            .collect();
        if members.len() > Self::LARGEST_GROUP {
            return refused(Refusal::Group);
        }
        let started = (self.started)();
        let session = self.control.session(group);
        for member in &members {
            let theirs = self.control.session(member.pid());
            let is_its_own = member.is_wholly_own(self.control.user())
                // One that is older had the group's number before.
                && member.id.start >= aim.id.start
                && self.refusal(member, &started).is_none()
                && (session.is_none() || theirs.is_none() || theirs == session);
            if !is_its_own {
                return refused(Refusal::Group);
            }
            let Some(shown) = shown.filter(|_| member.id != aim.id) else { continue };
            if self.stays(member, &started) {
                return refused(Refusal::GroupHolds);
            }
            if !shown.contains(&member.id) {
                return refused(Refusal::GroupChanged);
            }
        }
        self.control.send_to_group(group, signal).map_err(|fault| self.failed(fault, None))?;
        Ok(Answer::Sent { pinned: true })
    }

    /// A group's member that no signal to a group may reach: a pane's shell,
    /// an agent, a terraform that changes something. It may have become one
    /// after the person was asked.
    fn stays(&self, member: &Process, started: &Started) -> bool {
        if started.panes.contains(&member.id) {
            return true;
        }
        let path = self.control.identity(member.id).path;
        let file = path.as_deref().map(file_name);
        let is = |test: &dyn Fn(&str) -> bool| file.is_some_and(test) || test(&member.short_name);
        if is(&|name| Agent::of_process(name).is_some()) {
            return true;
        }
        let command = || {
            let wants = Wants { command: true, ..Wants::default() };
            let Arguments { command, .. } = self.control.arguments(member.id, wants);
            command.map(|raw| Command::masked(raw, file, &Nothing))
        };
        if is(&is_shell) {
            // On macOS a pane starts `login`, which starts the shell.
            return self.parent(member).is_some_and(|parent| {
                started.panes.contains(&parent.id) && !is_shell(&parent.short_name)
            });
        }
        // What can't be read may be either.
        let terraform = is(&is_terraform);
        match command() {
            None => terraform || is(&|name| interpreter(name).is_some()),
            Some(command) => command.agent().is_some() || (terraform && command.write().is_some()),
        }
    }

    /// Before a handle is taken. The process as it is now, or why nothing is
    /// sent to it.
    fn admit(&self, id: Id) -> Result<Process, Answer> {
        if id.pid <= 1 {
            return Err(Answer::Refused(Refusal::System));
        }
        if id.pid == self.app || id.pid == std::process::id() {
            return Err(Answer::Refused(Refusal::Overterm));
        }
        let process = self.read(id)?;
        match self.refusal(&process, &(self.started)()) {
            Some(refusal) => Err(Answer::Refused(refusal)),
            None => Ok(process),
        }
    }

    /// This very process, alive and the user's alone.
    fn read(&self, id: Id) -> Result<Process, Answer> {
        let Some(process) = self.control.process(id.pid) else {
            return Err(Answer::Ended { now: None });
        };
        if process.id != id {
            let path = self.control.identity(process.id).path;
            let name = path.as_deref().map_or(&*process.short_name, file_name);
            return Err(Answer::Ended { now: Some(name.to_owned()) });
        }
        if process.is_zombie() {
            return Err(Answer::Ended { now: None });
        }
        if !process.is_wholly_own(self.control.user()) {
            return Err(Answer::Refused(Refusal::NotYours));
        }
        Ok(process)
    }

    fn refusal(&self, process: &Process, started: &Started) -> Option<Refusal> {
        // What a test started is its child, as a helper is.
        if self.is_owned(process.id) {
            return None;
        }
        if started.groups.contains(&process.group) {
            return Some(Refusal::Helper);
        }
        match (self.place(process, started), &self.reach) {
            (Place::Helper, _) => Some(Refusal::Helper),
            (Place::Elsewhere, Reach::Own(_)) => Some(Refusal::Isolated),
            _ => None,
        }
    }

    /// Below a pane's own process, below another that Overterm started, or
    /// neither.
    fn place(&self, process: &Process, started: &Started) -> Place {
        let mut below = process.clone();
        for _ in 0..DEEPEST {
            if started.panes.contains(&below.id) {
                return Place::Pane;
            }
            let Some(above) = self.parent(&below) else { return Place::Elsewhere };
            if above.pid() == self.app {
                return Place::Helper;
            }
            below = above;
        }
        Place::Elsewhere
    }

    /// What started it, if that is there still: one that is younger only has
    /// its number.
    fn parent(&self, process: &Process) -> Option<Process> {
        if process.parent <= 1 || process.parent == process.pid() {
            return None;
        }
        self.control.process(process.parent).filter(|above| above.id.start <= process.id.start)
    }

    /// After the handle was taken: it is on the process that was shown, and
    /// that runs the same program still.
    fn check(&self, aim: &Aim, pinned: &dyn Pinned) -> Result<Process, Answer> {
        let process = self.read(aim.id)?;
        match (pinned.path(), &aim.path) {
            (Some(path), Some(shown)) if path != *shown => {
                Err(Answer::RunsAnother { path: Some(path) })
            }
            (Some(_), _) => Ok(process),
            // It went since, or its file did and it runs on.
            (None, _) => self.what_became(aim, pinned).map(|()| process),
        }
    }

    /// Whether the handle is on what was shown still. If it isn't: it ended,
    /// or runs another program.
    fn what_became(&self, aim: &Aim, pinned: &dyn Pinned) -> Result<(), Answer> {
        let read = self.read(aim.id);
        let path = self.control.identity(aim.id).path;
        match read {
            // It became one that runs as another user.
            Err(Answer::Refused(_)) => return Err(Answer::RunsAnother { path }),
            Err(ended) => return Err(ended),
            Ok(_) => {}
        }
        match pinned.is_same() {
            None => Err(Answer::Ended { now: None }),
            Some(false) => Err(Answer::RunsAnother { path }),
            Some(true) if aim.path.is_some() && path.is_some() && path != aim.path => {
                Err(Answer::RunsAnother { path })
            }
            Some(true) => Ok(()),
        }
    }

    /// `alone`: the person was asked about this one by itself.
    fn deliver(&self, signal: Signal, aim: &Aim, alone: bool) -> Result<Answer, Answer> {
        let Some(pinned) = self.control.pin(aim.id.pid) else {
            return self.by_number(signal, aim, alone);
        };
        let process = self.check(aim, &*pinned)?;
        self.by_handle(signal, aim, &process, &*pinned)
    }

    fn by_handle(
        &self,
        signal: Signal,
        aim: &Aim,
        process: &Process,
        pinned: &dyn Pinned,
    ) -> Result<Answer, Answer> {
        pinned.send(signal).map_err(|fault| self.failed(fault, Some((aim, pinned))))?;
        self.go_on(signal, process, || pinned.send(Signal::Continue));
        Ok(Answer::Sent { pinned: true })
    }

    fn by_number(&self, signal: Signal, aim: &Aim, alone: bool) -> Result<Answer, Answer> {
        // It may have had no handle because it ended.
        self.read(aim.id)?;
        if !alone || !matches!(signal, Signal::Terminate | Signal::Interrupt) {
            return Err(Answer::Refused(Refusal::Unpinned));
        }
        let path = self.control.identity(aim.id).path;
        if aim.path.is_some() && path.is_some() && path != aim.path {
            return Err(Answer::RunsAnother { path });
        }
        // Its start last: a number that is another's by now gets nothing.
        let process = self.read(aim.id)?;
        let pid = aim.id.pid;
        self.control.send(pid, signal).map_err(|fault| self.failed(fault, None))?;
        self.go_on(signal, &process, || self.control.send(pid, Signal::Continue));
        Ok(Answer::Sent { pinned: false })
    }

    /// One that is stopped can't act on being asked to end until it goes on.
    /// One that a debugger holds is left to it.
    fn go_on(&self, sent: Signal, to: &Process, go_on: impl FnOnce() -> Result<(), Fault>) {
        let asks = matches!(sent, Signal::Terminate | Signal::Interrupt);
        if asks && to.is_stopped() && !to.traced {
            let _ = go_on();
        }
    }

    fn failed(&self, fault: Fault, held: Option<(&Aim, &dyn Pinned)>) -> Answer {
        match fault {
            Fault::Gone => held
                .and_then(|(aim, pinned)| self.what_became(aim, pinned).err())
                .unwrap_or(Answer::Ended { now: None }),
            Fault::Missing => Answer::Refused(Refusal::Missing),
            Fault::Code(code) => Answer::Failed(code),
        }
    }
}

/// For a command line of which only what it is matters, and nothing is kept.
struct Nothing;

impl Masker for Nothing {
    fn words(&self, words: &[String]) -> Vec<String> {
        vec![String::new(); words.len()]
    }

    fn text(&self, _: &str) -> String {
        String::new()
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod real;
#[cfg(test)]
mod tests;
