//! One verb for several processes at once: a plain signal to each alone, asked
//! of the policy again just before. Whatever needs more than that — an agent,
//! an app, a terraform write — is left out with why, to be done alone.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::context::Context;
use crate::left_behind::{is_bulk_eligible, is_kept};
use crate::list::LeftIn;
use crate::owner::Owners;
use crate::policy::{Action, Class, Policy, Route, Rule, Verb};
use crate::process::{Id, Os};
use crate::question::{CRITICAL_ABOVE, Question, TYPED_ABOVE, name_of};
use crate::row::Row;
use crate::signal::{Aim, Signal};
use crate::snapshot::Snapshot;
use crate::subject::{Known, Reader, Subject};
use crate::text::displayed;

/// Who chose what is to be stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pick {
    /// The person ticked each: one that ignores the hang-up, or that they
    /// kept, may go too.
    Picked,
    /// All of a kind at once, as when a worktree is removed.
    Bulk,
    /// What was certainly left behind, and still is.
    Certain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Errand {
    Stop(Pick),
    ForceQuit,
    Suspend,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Refused {
    pub aim: Aim,
    pub name: String,
    pub why: String,
}

impl Refused {
    /// `acme-server (pid 4242): it has ended`.
    pub fn line(&self) -> String {
        displayed(&format!("{} (pid {}): {}", self.name, self.aim.id.pid, self.why))
    }
}

/// Whom the errand reaches, and whom it doesn't.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    pub send: Vec<Aim>,
    pub refused: Vec<Refused>,
}

/// What a question says of those it is about, beyond who they are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Told {
    pub names: HashMap<Id, String>,
    /// Beside a name: the ports, and why it is thought to be left behind.
    pub notes: HashMap<Id, String>,
    /// Where they were left, when that is what they are asked about for:
    /// `shop`.
    pub place: Option<String>,
}

impl Told {
    /// What was left behind in `place`, each with its ports and why:
    /// `acme-server (pid 4242) :8080 — left by a test run`.
    pub fn left_in(place: &LeftIn, rows: &[Arc<Row>]) -> Self {
        let mut told = Self { place: Some(displayed(place.title())), ..Self::default() };
        for row in rows {
            let ports = row.ports.iter().map(|port| format!(" :{port}"));
            let reason = row.owner.as_ref().and_then(|owner| owner.reason.clone());
            let reason = reason.map(|reason| format!(" — {reason}"));
            told.notes.insert(row.id(), ports.chain(reason).collect::<String>());
            told.names.insert(row.id(), row.name().to_owned());
        }
        told
    }

    fn line(&self, id: Id) -> String {
        let note = self.notes.get(&id).map_or("", String::as_str);
        format!("{} (pid {}){}", name_of(&self.names, id), id.pid, displayed(note))
    }
}

/// How many are named in a question.
const NAMED: usize = 20;

pub const KEPT: &str = "you kept it";
pub const ENDED: &str = "it has ended";

impl Errand {
    /// What each is sent.
    pub fn signal(self, os: Os) -> Signal {
        match self {
            Self::Stop(_) if os == Os::Windows => Signal::Kill,
            Self::Stop(_) => Signal::Terminate,
            Self::ForceQuit => Signal::Kill,
            Self::Suspend => Signal::Stop,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Stop(_) => "Stop",
            Self::ForceQuit => "Force Quit",
            Self::Suspend => "Suspend",
        }
    }

    /// `Stop 3 Processes`, for a menu and for a button.
    pub fn title(self, count: usize) -> String {
        match count {
            1 => format!("{} Process", self.word()),
            _ => format!("{} {count} Processes", self.word()),
        }
    }
}

impl Checked {
    /// Each of `aims` as `snapshot` has it.
    pub fn of(
        errand: Errand,
        aims: &[Aim],
        snapshot: &Snapshot,
        owners: &Owners,
        context: &Context,
        known: &Known,
    ) -> Self {
        let reader = Reader::new(snapshot, owners, context, known);
        let mut checked = Self::default();
        for aim in aims {
            let Some(subject) = reader.subject(aim.id) else {
                let (name, why) = ("a process".to_owned(), ENDED.to_owned());
                checked.refused.push(Refused { aim: aim.clone(), name, why });
                continue;
            };
            match refusal(errand, &subject, snapshot, owners, context) {
                Some(why) => {
                    checked.refused.push(Refused { aim: aim.clone(), name: subject.name, why });
                }
                None => checked.send.push(aim.clone()),
            }
        }
        checked
    }

    /// Of those that were asked about, the ones that `now` still sends to;
    /// never one that wasn't shown.
    pub fn at_button(&self, now: Self) -> Self {
        let shown: HashSet<Id> = self.send.iter().map(|aim| aim.id).collect();
        Self {
            send: now.send.into_iter().filter(|aim| shown.contains(&aim.id)).collect(),
            refused: now.refused.into_iter().filter(|one| shown.contains(&one.aim.id)).collect(),
        }
    }

    /// `None` when it reaches nobody.
    pub fn question(&self, errand: Errand, os: Os, told: &Told) -> Option<Question> {
        let count = self.send.len();
        if count == 0 {
            return None;
        }
        let more = |lines: &mut Vec<String>, count: usize| {
            if count > NAMED {
                lines.push(format!("…and {} more", count - NAMED));
            }
        };
        let named = self.send.iter().take(NAMED);
        let mut lines: Vec<String> = named.map(|aim| told.line(aim.id)).collect();
        more(&mut lines, count);
        if !self.refused.is_empty() {
            lines.extend([String::new(), "Left alone:".to_owned()]);
            lines.extend(self.refused.iter().take(NAMED).map(Refused::line));
            more(&mut lines, self.refused.len());
        }
        let signal = errand.signal(os);
        let does = match errand {
            _ if os == Os::Windows => {
                "Each is ended at once, by the process listed, alone: it can’t save anything \
                 first, and its children keep running."
            }
            Errand::Stop(_) => {
                "Each gets SIGTERM, by the process listed, alone: its children keep running."
            }
            Errand::ForceQuit => {
                "Each gets SIGKILL, by the process listed, alone: it can’t save anything first."
            }
            Errand::Suspend => {
                "Each gets SIGSTOP, by the process listed, alone; Resume All in the header \
                 continues them."
            }
        };
        lines.extend([String::new(), does.to_owned()]);
        lines.push(
            "Read again at the button: one that ended or changed since is left alone.".to_owned(),
        );
        let shown = self.send.iter().take(NAMED).map(|aim| aim.id.pid);
        let mut command = match os {
            Os::Windows => {
                format!(
                    "taskkill /F{}",
                    shown.map(|pid| format!(" /PID {pid}")).collect::<String>()
                )
            }
            _ => format!(
                "kill -{}{}",
                signal.name(),
                shown.map(|pid| format!(" {pid}")).collect::<String>()
            ),
        };
        if count > NAMED {
            command.push_str(" …");
        }
        lines.push(format!("The command it equals: {command}"));
        let processes = crate::text::count(count, "process", "processes");
        Some(Question {
            title: match &told.place {
                Some(place) => format!("{} {processes} left behind in {place}?", errand.word()),
                None => format!("{} {processes}?", errand.word()),
            },
            scope: None,
            detail: lines.join("\n"),
            button: errand.title(count),
            is_critical: signal == Signal::Kill || count > CRITICAL_ABOVE,
            typed_count: (count > TYPED_ABOVE).then_some(count),
        })
    }
}

/// Why it isn't sent the errand's signal here.
fn refusal(
    errand: Errand,
    subject: &Subject,
    snapshot: &Snapshot,
    owners: &Owners,
    context: &Context,
) -> Option<String> {
    let policy = Policy { os: snapshot.os, user: snapshot.user };
    let (target, id) = (&subject.target, subject.aim.id);
    let rule = |verb| policy.rule(verb, target, None);
    let why = match errand {
        Errand::Stop(pick) => {
            if pick != Pick::Picked {
                if is_kept(id, &context.kept, &snapshot.table) {
                    return Some(KEPT.to_owned());
                }
                if let Some(why) = policy.bulk_refusal(target) {
                    return Some(why.to_owned());
                }
            }
            if pick == Pick::Certain {
                let process = snapshot.table.get(id)?;
                let is_certain = owners
                    .get(id)
                    .is_some_and(|owner| is_bulk_eligible(owner, process, target.is_terraform()));
                if !is_certain {
                    return Some("no longer certainly left behind".to_owned());
                }
            }
            let signal = errand.signal(policy.os);
            match rule(Verb::Stop) {
                Rule::Refused(why) => return Some(why.into_owned()),
                Rule::Allowed { .. } if target.class == Class::Agent => {
                    "an agent: Stop Agent… alone"
                }
                Rule::Allowed { .. } if target.is_release() => "a release write: Stop… it alone",
                Rule::Allowed { action, .. } if action == Action::Signal(signal) => return None,
                Rule::Allowed { action: Action::QuitApp, .. } => "an app: Quit… it alone",
                Rule::Allowed { .. } if target.is_terraform() => {
                    "a terraform write: Interrupt it alone"
                }
                Rule::Allowed { .. } => "not a plain Stop: stop it from Activity alone",
                Rule::Route { .. } => "not a process to signal: stop it from Activity alone",
            }
        }
        Errand::ForceQuit => match rule(Verb::ForceQuit) {
            Rule::Refused(why) => return Some(why.into_owned()),
            Rule::Allowed { action: Action::Signal(Signal::Kill), .. } => return None,
            Rule::Allowed { action: Action::ForceQuitApp, .. } => "an app: Force Quit… it alone",
            _ => "not a process to signal: Force Quit… it alone",
        },
        Errand::Suspend => match rule(Verb::Suspend) {
            Rule::Refused(why) => return Some(why.into_owned()),
            Rule::Allowed { action: Action::Suspend, asks: false, .. } => return None,
            Rule::Allowed { action: Action::Suspend, .. } if target.is_app || target.in_app => {
                "an app: Suspend it alone"
            }
            Rule::Allowed { action: Action::Suspend, .. } => "a release write: Suspend it alone",
            Rule::Route { route: Route::SuspendPane, .. } => {
                "a pane’s job: Suspend it alone, with its pane"
            }
            Rule::Route { route: Route::SuspendTab, .. } => "the pane’s shell: Suspend Tab instead",
            _ => "not a process to suspend: Suspend it alone",
        },
    };
    Some(why.to_owned())
}

#[cfg(test)]
mod tests;
