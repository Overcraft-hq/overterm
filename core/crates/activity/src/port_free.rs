//! Freeing a port from a pane's pill: who holds it now, what the person is
//! asked, and whether it is free afterwards.

use std::sync::Arc;

use crate::command::Write;
use crate::context::Context;
use crate::owner::Owners;
use crate::pane_set::{Exclusion, PaneSet};
use crate::policy::{Action, Policy, Route, Rule, Verb};
use crate::process::{Id, Process};
use crate::question::{Closes, Question, Questions, quoted, say_write_lines};
use crate::signal::Signal;
use crate::snapshot::Snapshot;
use crate::subject::{Known, Reader, Subject};
use crate::text::displayed;

/// Who is asked about: whoever holds the port, or the terraform write above
/// it. A provider holds terraform's ports and is never the one interrupted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub subject: Subject,
    /// The one that has the port, where it is another.
    pub holds: Option<(u32, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    Holder(Box<Holder>),
    /// It has ended since it was listed. `now`: who has its number now.
    Ended {
        now: Option<String>,
    },
    /// It isn't of this pane any more.
    Elsewhere,
}

/// Reads who holds the port that the pill listed with `id`. `foreground`: the
/// group that has the pane's keyboard, as its terminal says it now.
pub fn read(
    id: Id,
    tag: &str,
    snapshot: &Snapshot,
    context: &Context,
    known: &Known,
    foreground: Option<u32>,
) -> Reading {
    let table = &snapshot.table;
    let Some(process) = table.get(id) else {
        let now = table.with_pid(id.pid).map(|now| snapshot.name(now.id).to_owned());
        return Reading::Ended { now };
    };
    let owners = Owners::of(snapshot, context);
    let reader = Reader::new(snapshot, &owners, context, known);
    let read = |process: &Process| {
        let mut subject = reader.subject(process.id)?;
        if let Some(foreground) = foreground {
            subject.target.in_foreground = foreground == process.group;
        }
        Some(subject)
    };
    let holder = |subject: Option<Subject>, holds| {
        let holder = subject.map(|subject| Reading::Holder(Box::new(Holder { subject, holds })));
        holder.unwrap_or(Reading::Elsewhere)
    };
    if snapshot.helpers.contains(&id) {
        return holder(read(process), None);
    }
    let Some(slice) = snapshot.pane(tag) else { return Reading::Elsewhere };
    let is_of_pane = |id: Id| slice.root == Some(id) || slice.placed().any(|placed| placed == id);
    if !is_of_pane(id) {
        return Reading::Elsewhere;
    }
    let terminal = context.pane(tag).and_then(|pane| pane.terminal);
    let set = PaneSet::of(slice, snapshot, terminal, &context.checkouts);
    let above = || {
        std::iter::once(process)
            .chain(table.ancestors(id).take(64))
            .take_while(|above| is_of_pane(above.id))
    };
    let why =
        above().map_while(|above| set.exclusion(above.id)).find(|why| *why != Exclusion::Below);
    if why == Some(Exclusion::AnotherPane) {
        return Reading::Elsewhere;
    }
    // What it is under, itself first: helm's plugins and terraform's
    // providers are part of the change.
    let writes = || above().filter_map(|above| Some((above, reader.target(above).write?)));
    let terraform = writes().find(|(_, write)| matches!(write, Write::Terraform(_)));
    let asked = terraform.as_ref().map_or(process, |(writer, _)| writer);
    let Some(mut subject) = read(asked) else { return Reading::Elsewhere };
    subject.target.write = terraform.map(|(_, write)| write).or_else(|| Some(writes().next()?.1));
    subject.target.is_app |= why == Some(Exclusion::App);
    subject.target.is_detached = process.ignores_hang_up
        || matches!(
            why,
            Some(Exclusion::IgnoresHangUp | Exclusion::OtherTerminal | Exclusion::Detached)
        );
    let holds = (subject.aim.id != id).then(|| (id.pid, snapshot.name(id).to_owned()));
    holder(Some(subject), holds)
}

impl Holder {
    pub fn rule(&self, policy: Policy) -> Rule {
        policy.rule(Verb::Free, &self.subject.target, None)
    }

    /// Before `rule` ends it. `None` where nothing is asked: a refusal says
    /// why instead.
    pub fn question(
        &self,
        rule: &Rule,
        port: u16,
        questions: &Questions,
        scope: Option<String>,
        closes: Closes<'_>,
    ) -> Option<Question> {
        let subject = &self.subject;
        let id = subject.aim.id;
        let quoted = quoted(&subject.name, id);
        let (action, is_critical) = match rule {
            Rule::Allowed { action, is_critical, .. } => (*action, *is_critical),
            Rule::Route { route: Route::ClosePane, .. } => {
                return Some(Question {
                    title: closes.title(),
                    scope,
                    detail: format!(
                        "{quoted} holds :{port}: the pane’s shell, which ends with the pane — and \
                         whatever runs in it."
                    ),
                    button: closes.button().to_owned(),
                    ..Question::default()
                });
            }
            _ => return None,
        };
        let mut lines = vec![match &self.holds {
            Some((pid, name)) => {
                format!("It holds :{port} under it: “{}” (pid {pid}).", displayed(name))
            }
            None => format!("It holds :{port}."),
        }];
        let (title, button) = match action {
            Action::InterruptPane => {
                lines.push(
                    "⌃C is typed into the pane, as if you pressed it: its foreground job stops as \
                     it does for ⌃C."
                        .to_owned(),
                );
                (format!("Interrupt {quoted}?"), "Interrupt")
            }
            Action::Signal(Signal::Interrupt) => {
                lines.extend(questions.says(Signal::Interrupt, None));
                (format!("Interrupt {quoted}?"), "Interrupt")
            }
            Action::Signal(signal) => {
                let agent = subject.as_agent();
                lines.extend(questions.says(signal, agent));
                match agent {
                    Some(agent) => {
                        (format!("Stop {} (pid {})?", agent.name(), id.pid), "Stop Agent")
                    }
                    None => (format!("Stop {quoted}?"), "Stop Process"),
                }
            }
            // The others are the page's.
            _ => return None,
        };
        lines.extend(say_write_lines(subject.target.write.as_ref()));
        lines.extend(questions.which(&subject.aim, subject.started, subject.command.as_deref()));
        match subject.children {
            0 => {}
            _ if action == Action::InterruptPane => {}
            1 => lines.push("Its child keeps running.".to_owned()),
            children => lines.push(format!("Its {children} children keep running.")),
        }
        let equals = questions.equals(action, id, std::iter::once(id));
        lines.push(format!("The command it equals: {equals}"));
        Some(Question {
            title,
            scope,
            detail: lines.join("\n"),
            button: button.to_owned(),
            is_critical,
            typed_count: None,
        })
    }

    /// Why what was asked isn't done after all: `now`, read when the question
    /// was answered, is another process or falls under another rule.
    pub fn changed(&self, rule: &Rule, now: &Reading, port: u16, policy: Policy) -> Option<String> {
        let Reading::Holder(now) = now else {
            return Some(format!(
                "What held :{port} ended or left the pane while you were asked: nothing was sent."
            ));
        };
        let is_same = now.subject.aim.id == self.subject.aim.id && now.rule(policy) == *rule;
        (!is_same).then(|| {
            format!(
                "What holds :{port} changed while you were asked: nothing was sent — free it \
                 again to be asked about what it is now."
            )
        })
    }
}

/// Why Ctrl-C isn't typed after all. `now`: the process, read again.
/// `foreground`: the group that has the pane's keyboard now, and `leader` its
/// leader's name.
pub fn interrupt_refusal(
    asked: &Subject,
    now: Option<&Process>,
    foreground: Option<u32>,
    leader: Option<&str>,
) -> Option<String> {
    let Some(now) = now.filter(|now| now.id == asked.aim.id && !now.is_zombie()) else {
        return Some("It ended before ⌃C was typed: nothing was sent.".to_owned());
    };
    if foreground == Some(asked.group) && now.group == asked.group {
        return None;
    }
    Some(match leader {
        Some(leader) => {
            format!("The pane now runs “{}”: nothing was typed.", displayed(leader))
        }
        None => "It is no longer the pane’s foreground job: nothing was typed.".to_owned(),
    })
}

/// A title and what is said below it, where a port isn't freed from here.
pub fn refusal(why: &str, port: u16) -> (String, String) {
    (format!("Overterm doesn’t free :{port} from here"), why.to_owned())
}

/// Before the container that publishes the port is stopped.
pub fn container_question(name: &str, port: u16) -> Question {
    let name = displayed(name);
    Question {
        title: format!("Stop container “{name}”?"),
        detail: format!(
            "It publishes :{port}; Docker’s engine holds the socket. The engine stops it, as the \
             Docker page’s Stop does.\nThe command it equals: docker stop {name}"
        ),
        button: "Stop Container".to_owned(),
        ..Question::default()
    }
}

/// Before a port-forward of Overterm's is stopped.
pub fn forward_question(target: &str, port: u16, scope: Option<String>) -> Question {
    Question {
        title: format!("Stop the forward to {}?", displayed(target)),
        scope,
        detail: format!(
            "Overterm’s own kubectl port-forward holds :{port}. Stop Forward ends it and frees the \
             port; the pods aren’t touched."
        ),
        button: "Stop Forward".to_owned(),
        ..Question::default()
    }
}

/// What became of a port that was to be freed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Freeing {
    Waiting,
    Free,
    /// By the one that was to be ended; by nobody that is known, where a
    /// container or a forward held it.
    StillHeld(Option<u32>),
    /// Somebody started since holds it.
    CameBack(u32),
    /// The one is gone. This one had the port together with it.
    Inherited(u32),
}

impl Freeing {
    /// `holders`: everyone who holds the port now. `freed`: who was to be
    /// ended, unless it was a container's or a forward's port. `sent`: when,
    /// on the clock of the processes' starts. `is_last`: nobody looks again.
    pub fn of(holders: &[Id], freed: Option<Id>, sent: u64, is_last: bool) -> Self {
        let Some(oldest) = holders.iter().min_by_key(|id| id.start) else { return Self::Free };
        if let Some(freed) = freed.filter(|freed| holders.contains(freed)) {
            return if is_last { Self::StillHeld(Some(freed.pid)) } else { Self::Waiting };
        }
        let new = holders.iter().filter(|id| id.start > sent).min_by_key(|id| id.start);
        match new {
            Some(new) => Self::CameBack(new.pid),
            None if !is_last => Self::Waiting,
            None if freed.is_none() => Self::StillHeld(Some(oldest.pid)),
            None => Self::Inherited(oldest.pid),
        }
    }

    pub fn label(self, port: u16) -> String {
        match self {
            Self::Waiting => format!(":{port} freeing…"),
            Self::Free => format!(":{port} is free"),
            Self::StillHeld(Some(pid)) => format!(":{port} still held — pid {pid}"),
            Self::StillHeld(None) => format!(":{port} still held"),
            Self::CameBack(pid) => format!(":{port} came back as pid {pid}"),
            Self::Inherited(pid) => {
                format!(":{port} still held by pid {pid}, which held it with the one freed")
            }
        }
    }
}

/// What became of a process that was asked to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stopping {
    Waiting,
    Stopped,
    /// Force Quit is offered.
    StillRunning,
    /// Its supervisor started it again.
    CameBack(u32),
}

/// A process that was asked to stop, as it was then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    pub id: Id,
    pub name: String,
    pub path: Option<Arc<str>>,
    /// Its parent's number then.
    pub parent: u32,
    pub ports: Vec<u16>,
}

impl Stopped {
    /// How often it is looked at, a second apart.
    pub const LOOKS: u32 = 5;

    /// What a reading says of it. `sent`: when it was asked, on the clock of
    /// the processes' starts.
    pub fn now(&self, snapshot: &Snapshot, sent: u64, is_last: bool) -> Stopping {
        let process = snapshot.table.get(self.id);
        if process.is_some_and(|process| !process.is_zombie()) {
            return if is_last { Stopping::StillRunning } else { Stopping::Waiting };
        }
        let took_its_place = |process: &&Process| {
            if !process.is_own(snapshot.user) || process.is_zombie() || process.id.start <= sent {
                return false;
            }
            let Some(facts) = snapshot.facts.get(&process.id) else { return false };
            let is_same = self.path.is_some()
                && facts.program.path.as_deref() == self.path.as_deref()
                && process.parent == self.parent;
            is_same || facts.ports().iter().any(|port| self.ports.contains(port))
        };
        let back = snapshot.table.processes().iter().find(took_its_place);
        back.map_or(Stopping::Stopped, |back| Stopping::CameBack(back.pid()))
    }

    pub fn label(&self, state: Stopping) -> String {
        let quoted = quoted(&self.name, self.id);
        match state {
            Stopping::Waiting => format!("Stopping {quoted}…"),
            Stopping::Stopped => format!("Stopped {quoted}"),
            Stopping::StillRunning => format!("{quoted} still running — Force Quit…"),
            Stopping::CameBack(pid) => format!("{quoted} came back as pid {pid}"),
        }
    }
}

#[cfg(test)]
mod tests;
