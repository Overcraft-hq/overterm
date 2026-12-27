//! How a port of the list is freed: whoever holds it has a stop of its own,
//! and the person's own processes the verb of the list. Nobody else's is ever
//! touched.

use std::collections::HashSet;

use crate::context::Context;
use crate::owner::Owners;
use crate::policy::{Policy, Rule, Verb};
use crate::port_free::container_question;
use crate::ports::launchd::{Job, is_plain_label};
use crate::ports::{PortKind, PortOwner, PortRow};
use crate::process::{Id, Os};
use crate::question::{Closes, Question, Questions};
use crate::snapshot::Snapshot;
use crate::sockets::Protocol;
use crate::subject::{Known, Reader, Subject};
use crate::text::displayed;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The Docker page's.
    StopContainer { name: String, project: Option<String> },
    /// A port-forward of Overterm's, by its process.
    StopForward { pid: u32, target: String },
    /// A database connection's, by its ssh.
    Disconnect { pid: u32, name: String },
    /// launchd would start it again: its own stop is typed into a new tab,
    /// and run.
    StopService(Job),
    /// AirPlay Receiver's switch in System Settings, which is opened.
    AirPlay,
    /// Another user's: the command that says who it is is typed into a new
    /// tab, and not run.
    WhoHolds { user: String },
    /// One of the person's own.
    Stop(Id),
    /// Nothing here frees it, and why.
    Refused(String),
}

/// Where AirPlay Receiver is turned off.
pub const AIR_PLAY_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.AirDrop-Handoff-Settings.extension";

impl PortRow {
    /// `None` for what isn't a listening port.
    pub fn step(&self, os: Os) -> Option<Step> {
        if self.kind != PortKind::Listener {
            return None;
        }
        let refused = |why: &str| Step::Refused(why.to_owned());
        let part_of = || match os {
            Os::Mac => refused("Part of macOS; it would start again."),
            _ => refused("Part of the system; it would start again."),
        };
        Some(match &self.owner {
            PortOwner::Container { name, project } => {
                Step::StopContainer { name: name.clone(), project: project.clone() }
            }
            PortOwner::Forward(target) => match self.pid() {
                Some(pid) => Step::StopForward { pid, target: target.clone() },
                None => refused("The forward is restarting: free it again in a moment."),
            },
            PortOwner::Tunnel(name) => match self.pid() {
                Some(pid) => Step::Disconnect { pid, name: name.clone() },
                None => refused("The tunnel has no process now."),
            },
            PortOwner::Bridge => refused(
                "Overterm’s agent bridge: it closes when no agent setting needs it (Settings ▸ \
                 Agents).",
            ),
            PortOwner::Overterm => {
                refused("Overterm’s own: it closes with what opened it, and when Overterm quits.")
            }
            PortOwner::AnotherOverterm => refused("Another Overterm’s: quit it there."),
            PortOwner::Engine(name) => Step::Refused(format!(
                "{name}’s engine holds every container’s ports: stop a container, or quit {name} \
                 from its menu."
            )),
            PortOwner::Known(holder) if holder.is_air_play() => Step::AirPlay,
            PortOwner::Known(holder) if holder.word == "container" => Step::Refused(format!(
                "{} holds every container’s ports: stop a container, or quit the engine from its \
                 menu.",
                holder.name
            )),
            PortOwner::Known(holder) if holder.is_system => part_of(),
            PortOwner::Known(_) if self.user.is_some() => self.who_holds(os),
            PortOwner::Held(socket) => Step::Refused(format!(
                "{}.",
                self.note.clone().unwrap_or_else(|| {
                    format!("launchd holds :{} for {}", self.port, socket.label)
                })
            )),
            // Any process can say this label of itself, and a control
            // character acts even between quotes when it is typed.
            PortOwner::Service(job) if !is_plain_label(&job.label) => {
                refused("Its label holds characters a shell would act on: stop it where it runs.")
            }
            PortOwner::Service(job) => Step::StopService(job.clone()),
            PortOwner::System => part_of(),
            PortOwner::OtherUser(_) => self.who_holds(os),
            PortOwner::Pane
            | PortOwner::App(_)
            | PortOwner::Elsewhere
            | PortOwner::LeftBehind
            | PortOwner::Known(_) => match self.holder.filter(|id| id.pid > 1) {
                Some(id) => Step::Stop(id),
                None => refused("No process holds it now: list it again in a moment."),
            },
        })
    }

    fn who_holds(&self, os: Os) -> Step {
        if self.pid().is_some_and(|pid| pid <= 1) {
            let why = match os {
                Os::Mac => "launchd holds it for a job: part of macOS.",
                _ => "The system’s first process holds it for a service.",
            };
            return Step::Refused(why.to_owned());
        }
        let user = self.user.as_deref().unwrap_or_default().to_owned();
        Step::WhoHolds { user }
    }

    /// Why the verb is greyed.
    pub fn refusal(&self, os: Os) -> Option<String> {
        match self.step(os) {
            None => Some("Only a listening port is freed".to_owned()),
            Some(Step::Refused(why)) => Some(why),
            Some(_) => None,
        }
    }
}

impl Step {
    pub fn title(&self, port: u16) -> String {
        match self {
            Self::StopContainer { .. } => "Stop Container…".to_owned(),
            Self::StopForward { .. } => "Stop Forward…".to_owned(),
            Self::Disconnect { .. } => "Disconnect…".to_owned(),
            Self::StopService(_) => "Stop the Service…".to_owned(),
            Self::AirPlay => "Turn Off AirPlay Receiver…".to_owned(),
            Self::WhoHolds { .. } => format!("Who Holds :{port}…"),
            Self::Stop(_) | Self::Refused(_) => format!("Free :{port}…"),
        }
    }

    /// What is typed into a new tab.
    pub fn command(&self, row: &PortRow, snapshot: &Snapshot) -> Option<String> {
        let port = row.port;
        match self {
            Self::StopService(job) if is_plain_label(&job.label) => Some(match job.formula() {
                Some(formula) => format!("brew services stop {formula}"),
                None => format!("launchctl bootout gui/{}/{}", snapshot.user.0, job.label),
            }),
            Self::WhoHolds { .. } => Some(match (snapshot.os, row.protocol) {
                (Os::Windows, _) => format!("netstat -ano | findstr :{port}"),
                (Os::Linux, Some(Protocol::Udp)) => format!("sudo ss -lunp sport = :{port}"),
                (Os::Linux, _) => format!("sudo ss -ltnp sport = :{port}"),
                (Os::Mac, Some(Protocol::Udp)) => format!("sudo lsof -nP -iUDP:{port}"),
                (Os::Mac, _) => format!("sudo lsof -nP -iTCP:{port} -sTCP:LISTEN"),
            }),
            _ => None,
        }
    }

    /// The command is run too. One that asks for a password isn't: Return is
    /// the person's.
    pub fn is_run(&self) -> bool {
        matches!(self, Self::StopService(_))
    }

    /// `None` where nothing is asked, or the verb asks with its own
    /// ([`Plan::question`]).
    pub fn question(&self, row: &PortRow, snapshot: &Snapshot) -> Option<Question> {
        let port = row.port;
        let holder = || row.pid().map(|pid| format!("{} (pid {pid})", displayed(row.said_name())));
        let command = || displayed(&self.command(row, snapshot).unwrap_or_default());
        let (title, scope, detail, button) = match self {
            Self::Refused(_) | Self::Stop(_) => return None,
            Self::StopContainer { name, project } => {
                let places = [
                    ("compose project", project.as_deref()),
                    ("checkout", row.checkout.as_deref()),
                ];
                let places: Vec<String> = places
                    .into_iter()
                    .filter_map(|(what, name)| Some(format!("{what} {}", displayed(name?))))
                    .collect();
                let scope = (!places.is_empty()).then(|| places.join(" · "));
                return Some(Question { scope, ..container_question(name, port) });
            }
            Self::StopForward { pid, target } => (
                format!("Stop the forward to {}?", displayed(target)),
                row.title.as_ref().map(|title| format!("from tab {}", title.quoted())),
                format!(
                    "Overterm’s own kubectl port-forward (pid {pid}) holds :{port}. Stop Forward \
                     ends it and frees the port; the pods aren’t touched."
                ),
                "Stop Forward",
            ),
            Self::Disconnect { pid, name } => (
                format!("Disconnect “{}”?", displayed(name)),
                None,
                format!(
                    "Its ssh tunnel (pid {pid}) holds :{port}. Disconnect closes the connection \
                     and its tunnel, as the Database’s Disconnect does."
                ),
                "Disconnect",
            ),
            Self::StopService(job) => (
                format!("{} holds :{port} — stop the service?", displayed(&job.label)),
                holder(),
                format!(
                    "A service launchd keeps running: a SIGTERM would only see it started again. \
                     Its own stop is typed and run in a new tab:\n{}",
                    command()
                ),
                "Stop the Service",
            ),
            Self::AirPlay => (
                format!("AirPlay Receiver holds :{port}"),
                None,
                "ControlCenter holds it while AirPlay Receiver is on. It is turned off in System \
                 Settings ▸ General ▸ AirDrop & Handoff, which opens there; Overterm changes no \
                 setting itself."
                    .to_owned(),
                "Open System Settings",
            ),
            Self::WhoHolds { user } => (
                format!(
                    "Owned by {}: Overterm doesn’t signal it",
                    if user.is_empty() { "another user".to_owned() } else { displayed(user) }
                ),
                holder(),
                format!(
                    "Overterm signals only your own processes, and never asks for a password. To \
                     see who holds :{port}, this is typed into a new tab — Return is yours to \
                     press:\n{}",
                    command()
                ),
                "Type It in a New Tab",
            ),
        };
        let button = button.to_owned();
        Some(Question { title, scope, detail, button, ..Question::default() })
    }
}

/// What is said instead of a question, where the port isn't any more held as
/// the list said. `holders`: those of this user's that hold it now.
pub fn changed(row: &PortRow, step: &Step, holders: &[Id], snapshot: &Snapshot) -> Option<String> {
    // An engine's or another user's isn't among this user's.
    if matches!(step, Step::StopContainer { .. } | Step::WhoHolds { .. }) {
        return None;
    }
    let listed = row.holder?;
    if holders.contains(&listed) {
        return None;
    }
    let port = row.port;
    Some(match holders.iter().min() {
        Some(now) => format!(
            ":{port} is now held by {} (pid {}): nothing was asked — free it again to be asked \
             about what it is now.",
            displayed(snapshot.name(*now)),
            now.pid
        ),
        None => format!(":{port} is free now: nothing was asked, nothing done."),
    })
}

/// Another of this user's that has the port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherHolder {
    pub id: Id,
    pub name: String,
    /// It inherited the very socket.
    pub shares_socket: bool,
}

/// What freeing a port of the person's own does. Made when the question is
/// put, and once more when it is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub port: u16,
    pub protocol: Protocol,
    /// Whom the verb is for: the holder, or the terraform write above it.
    pub subject: Subject,
    pub rule: Rule,
    /// Who has the port, which is watched afterwards.
    pub holder: Id,
    pub holder_name: String,
    /// Nobody of these is ended, and the port stays open as long as one runs.
    pub others: Vec<OtherHolder>,
}

impl Plan {
    /// How far up a write is looked for.
    const ABOVE: usize = 64;

    /// `None` once the holder is gone. `holders`: those of this user's that
    /// hold the port now.
    pub fn new(
        row: &PortRow,
        holders: &[Id],
        snapshot: &Snapshot,
        owners: &Owners,
        context: &Context,
        known: &Known,
    ) -> Option<Self> {
        let holder = row.holder?;
        let protocol = row.protocol?;
        let reader = Reader::new(snapshot, owners, context, known);
        let subject = subject(holder, context.app, snapshot, &reader)?;
        let handles = |id: Id| -> HashSet<u64> {
            let sockets = snapshot.facts.get(&id).and_then(|facts| facts.sockets.as_ref());
            let held = sockets.into_iter().flat_map(|one| one.holding(protocol, row.port));
            held.map(|socket| socket.handle).filter(|handle| *handle != 0).collect()
        };
        let own = handles(holder);
        let is_other = |id: &&Id| **id != holder && **id != subject.aim.id;
        let mut others: Vec<OtherHolder> = holders
            .iter()
            .filter(is_other)
            .map(|id| OtherHolder {
                id: *id,
                name: snapshot.name(*id).to_owned(),
                shares_socket: !own.is_disjoint(&handles(*id)),
            })
            .collect();
        others.sort_by_key(|other| other.id);
        let policy = Policy { os: snapshot.os, user: snapshot.user };
        Some(Self {
            port: row.port,
            protocol,
            rule: policy.rule(Verb::FreePort, &subject.target, None),
            subject,
            holder,
            holder_name: snapshot.name(holder).to_owned(),
            others,
        })
    }

    fn said_port(&self) -> String {
        match self.protocol {
            Protocol::Tcp => format!(":{}", self.port),
            Protocol::Udp => format!(":{}/udp", self.port),
        }
    }

    /// The verb's own question, with the port and who else has it.
    pub fn question(
        &self,
        questions: &Questions,
        scope: Option<String>,
        closes: Closes<'_>,
    ) -> Option<Question> {
        let mut question =
            questions.of(Verb::FreePort, &self.rule, &self.subject, scope, closes)?;
        let port = self.said_port();
        let mut lines = vec![if self.holder == self.subject.aim.id {
            format!("It holds {port}.")
        } else {
            format!(
                "It runs “{}” (pid {}), which holds {port}: the write is interrupted, never what \
                 it runs.",
                displayed(&self.holder_name),
                self.holder.pid
            )
        }];
        lines.extend(question.detail.lines().map(str::to_owned));
        let is_equal = |line: &String| line.starts_with("The command it equals");
        let equals = lines.pop_if(|line| is_equal(line));
        if !self.others.is_empty() {
            lines.push(format!(
                "Also holding {port} — a Free ends none of them, and the port stays open until \
                 each has ended:"
            ));
        }
        for other in &self.others {
            let how = if other.shares_socket {
                "the same socket, inherited"
            } else {
                "a socket of its own"
            };
            lines.push(format!("  pid {} {} — {how}", other.id.pid, displayed(&other.name)));
        }
        lines.extend(equals);
        question.detail = lines.join("\n");
        Some(question)
    }

    /// Why what was asked isn't done after all. `now`: the plan made again,
    /// when the question was answered.
    pub fn changed(&self, now: Option<&Self>, holders: &[Id]) -> Option<String> {
        let port = self.said_port();
        let is_there = |now: &&Self| {
            now.subject.aim.id == self.subject.aim.id
                && now.holder == self.holder
                && holders.contains(&self.holder)
        };
        let Some(now) = now.filter(is_there) else {
            return Some(format!(
                "What held {port} ended or let it go while you were asked: nothing was sent."
            ));
        };
        (now.rule != self.rule).then(|| {
            format!(
                "What holds {port} changed while you were asked: nothing was sent — free it again \
                 to be asked about what it is now."
            )
        })
    }
}

/// The holder, or the terraform write it runs under, which alone is
/// interrupted: a provider holds terraform's ports. Under Helm's or Pulumi's
/// it is marked as that one's.
fn subject(holder: Id, app: u32, snapshot: &Snapshot, reader: &Reader) -> Option<Subject> {
    let mut subject = reader.subject(holder)?;
    if subject.target.is_terraform() {
        return Some(subject);
    }
    let above = snapshot.table.ancestors(holder).take(Plan::ABOVE).take_while(|process| {
        process.pid() > 1 && process.pid() != app && process.is_wholly_own(snapshot.user)
    });
    for process in above {
        let Some(above) = reader.subject(process.id) else { break };
        if above.target.is_terraform() {
            return Some(above);
        }
        if above.target.is_release() && !subject.target.is_release() {
            subject.target.write.clone_from(&above.target.write);
        }
    }
    Some(subject)
}

#[cfg(test)]
mod tests;
