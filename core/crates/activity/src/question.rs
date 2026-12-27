//! What the person is asked before something is done to a process: which one
//! it is, to the last character, what happens to it, what goes on without it,
//! and the command that would do the same.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::agent::Agent;
use crate::command::Write;
use crate::policy::{Action, Class, Route, Rule, Stopper, Verb, words};
use crate::process::{Id, Os};
use crate::signal::{Aim, Answer, Priority, Signal};
use crate::subject::{Member, Subject};
use crate::text::{displayed, file_name};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Question {
    pub title: String,
    /// `Tab “web” · feature-x · Claude`.
    pub scope: Option<String>,
    pub detail: String,
    pub button: String,
    pub is_critical: bool,
    /// So many are ended that their number has to be typed.
    pub typed_count: Option<usize>,
}

/// More than this many at once is grave.
pub const CRITICAL_ABOVE: usize = 10;
/// More than this many, and the person types how many.
pub const TYPED_ABOVE: usize = 50;

/// `scope` of a question: where the process is.
pub fn scope(tab: &str, checkout: Option<&str>, agent: Option<Agent>) -> String {
    let mut scope = format!("Tab “{}”", displayed(tab));
    for more in [checkout, agent.map(Agent::name)].into_iter().flatten() {
        scope.push_str(" · ");
        scope.push_str(more);
    }
    scope
}

/// Puts the questions, in the words of one system and the time of one place.
#[derive(Debug, Clone)]
pub struct Questions {
    pub os: Os,
    pub zone: TimeZone,
}

/// What closing the pane closes.
#[derive(Debug, Clone, Copy)]
pub enum Closes<'a> {
    Pane,
    /// It is the only one of the tab with this title.
    Tab(&'a str),
}

impl Closes<'_> {
    pub(crate) fn title(self) -> String {
        match self {
            Self::Pane => "Close this pane?".to_owned(),
            Self::Tab(title) => format!("Close tab “{}”?", displayed(title)),
        }
    }

    pub(crate) fn button(self) -> &'static str {
        match self {
            Self::Pane => "Close Pane",
            Self::Tab(_) => "Close Tab",
        }
    }
}

struct Lines(Vec<String>);

impl Lines {
    fn say(&mut self, line: impl Into<String>) {
        self.0.push(line.into());
    }

    fn list<'a>(&mut self, listed: impl Iterator<Item = (Id, &'a str)>) {
        for (id, name) in listed {
            self.say(format!("  pid {} {}", id.pid, displayed(name)));
        }
    }

    fn left_out<'a>(&mut self, title: &str, members: impl Iterator<Item = &'a Member>) {
        let mut members = members.peekable();
        if members.peek().is_some() {
            self.say(title);
        }
        for member in members {
            let why = member.refusal.unwrap_or(words::TERRAFORM_SUSPEND);
            self.say(format!("  pid {} {} — {why}", member.aim.id.pid, displayed(&member.name)));
        }
    }
}

/// `“vite” (pid 4242)`.
pub fn quoted(name: &str, id: Id) -> String {
    format!("“{}” (pid {})", displayed(name), id.pid)
}

fn pids(ids: impl Iterator<Item = Id>) -> String {
    ids.map(|id| id.pid.to_string()).collect::<Vec<_>>().join(" ")
}

impl Questions {
    /// In the words of this system, at the person's place.
    pub fn here(os: Os) -> Self {
        Self { os, zone: TimeZone::system() }
    }

    /// Before `verb` does to `subject` what `rule` says. `None` where nothing
    /// is asked here: it is refused, or its owner asks.
    pub fn of(
        &self,
        verb: Verb,
        rule: &Rule,
        subject: &Subject,
        scope: Option<String>,
        closes: Closes<'_>,
    ) -> Option<Question> {
        let quoted = quoted(&subject.name, subject.aim.id);
        let mut lines = Lines(Vec::new());
        let (title, button, is_critical) = match rule {
            Rule::Refused(_) => return None,
            Rule::Route { route: Route::ClosePane, .. } => {
                lines.say(format!(
                    "{quoted} is the pane’s own shell: it ends with the pane — and whatever runs \
                     in it."
                ));
                self.identity(subject, &mut lines);
                (closes.title(), closes.button().to_owned(), false)
            }
            Rule::Route { route: route @ (Route::SuspendTab | Route::ResumeTab), .. } => {
                let (verb, done) = match route {
                    Route::SuspendTab => ("Suspend", "suspended"),
                    _ => ("Resume", "resumed"),
                };
                lines.say(format!(
                    "{quoted} is the pane’s own shell: its tab is {done} with it, as the tab’s \
                     menu does."
                ));
                (format!("{verb} this tab?"), format!("{verb} Tab"), false)
            }
            Rule::Route { .. } => return None,
            Rule::Allowed { action, is_critical, .. } => {
                let (title, button, count) = self.what(verb, *action, subject, &mut lines)?;
                self.beside(*action, subject, &mut lines);
                (title, button, *is_critical || count > CRITICAL_ABOVE)
            }
        };
        let detail = lines.0.join("\n");
        Some(Question { title, scope, detail, button, is_critical, typed_count: None })
    }

    /// The title, the button and how many it is about; what happens is said.
    fn what(
        &self,
        verb: Verb,
        action: Action,
        subject: &Subject,
        lines: &mut Lines,
    ) -> Option<(String, String, usize)> {
        let quoted = quoted(&subject.name, subject.aim.id);
        let group = subject.group;
        Some(match action {
            Action::InterruptPane => match subject.as_agent() {
                Some(agent) => {
                    let name = agent.name();
                    lines.say(format!(
                        "⌃C is typed into {name}’s pane: it cancels the turn, and waits for you \
                         there."
                    ));
                    (format!("Interrupt {name}’s turn?"), "Interrupt Turn".to_owned(), 1)
                }
                None => {
                    lines.say(
                        "⌃C is typed into its pane, as if you pressed it — not a SIGINT to its \
                         group: a full-screen program in raw mode reads it as a key, its own way.",
                    );
                    (format!("Interrupt {quoted}?"), "Interrupt".to_owned(), 1)
                }
            },
            Action::Signal(signal) => {
                let (title, button) = self.title(verb, signal, subject);
                self.say(verb, signal, subject, lines);
                (title, button, 1)
            }
            Action::SignalTree(signal) => {
                let count = subject.stopped_with_it().count() + 1;
                let how = self.sent(signal);
                lines.say(format!(
                    "Each {how} by itself, parents first, so a supervisor can’t start again what \
                     follows:"
                ));
                lines.list(subject.stopped_with_it().map(|one| (one.aim.id, &*one.name)));
                let left = subject.tree.iter().filter(|member| member.refusal.is_some());
                lines.left_out("Left out, each asked about alone:", left);
                let title = format!("Stop {quoted} and its tree — {count} processes?");
                (title, format!("Stop {count} Processes"), count)
            }
            Action::SignalGroup(signal) => {
                let count = subject.group_members.len() + 1;
                let name = signal.name();
                lines.say(format!(
                    "killpg({group}, SIG{name}), once every member is checked again just before:"
                ));
                lines.list(subject.group_members.iter().map(|one| (one.aim.id, &*one.name)));
                let verb = if signal == Signal::Interrupt { "Interrupt" } else { "Stop" };
                let title =
                    format!("{verb} the process group {group} of {quoted} — {count} processes?");
                (title, format!("{verb} Group"), count)
            }
            Action::QuitApp => {
                let or_else = match self.os {
                    Os::Windows => "",
                    _ => {
                        " If it can’t be asked, it is sent SIGTERM by the process Overterm listed."
                    }
                };
                lines.say(format!(
                    "The app is asked to quit, as its Quit menu item does: it may ask to save its \
                     documents first, or refuse.{or_else}"
                ));
                (format!("Quit {quoted}?"), "Quit".to_owned(), 1)
            }
            Action::ForceQuitApp => {
                lines.say("It ends at once: what it hasn’t saved is lost.");
                (format!("Force Quit {quoted}?"), "Force Quit".to_owned(), 1)
            }
            Action::Suspend
            | Action::Resume
            | Action::Background
            | Action::NormalPriority
            | Action::LowerPriority => return None,
        })
    }

    /// What it was in the middle of, which it is, what it holds, and who
    /// stays.
    fn beside(&self, action: Action, subject: &Subject, lines: &mut Lines) {
        say_write(subject.target.write.as_ref(), lines);
        if subject.target.in_app {
            lines.say(
                "It runs inside an app: stopping a helper can leave its app broken, or start it \
                 again.",
            );
        }
        self.identity(subject, lines);
        if !subject.listening.is_empty() {
            lines.say(format!("It listens on {}.", listed_ports(&subject.listening)));
        }
        let ends = match action {
            Action::Signal(signal) => !matches!(signal, Signal::Stop | Signal::Continue),
            Action::QuitApp | Action::ForceQuitApp => true,
            _ => false,
        };
        match subject.children {
            1 if ends => lines.say("Its child keeps running — Stop Its Tree… ends it too."),
            children if ends && children > 1 => lines.say(format!(
                "Its {children} children keep running — Stop Its Tree… ends them too."
            )),
            _ => {}
        }
        if let Some((pid, name)) = &subject.supervisor
            && action != Action::InterruptPane
        {
            lines.say(format!(
                "“{}” (pid {pid}), its parent, may start it again — Stop Its Parent… is there.",
                displayed(name)
            ));
        }
        let members = std::iter::once(subject.aim.id)
            .chain(subject.stopped_with_it().map(|member| member.aim.id));
        lines.say(format!(
            "The command it equals: {}",
            self.equals(action, subject.aim.id, members)
        ));
    }

    fn title(&self, verb: Verb, signal: Signal, subject: &Subject) -> (String, String) {
        let id = subject.aim.id;
        let quoted = quoted(&subject.name, id);
        let (title, button) = match signal {
            Signal::Terminate | Signal::Kill if !forces(verb) => match subject.as_agent() {
                Some(agent) => (format!("Stop {} (pid {})?", agent.name(), id.pid), "Stop Agent"),
                None => (format!("Stop {quoted}?"), "Stop Process"),
            },
            Signal::Kill => (format!("Force Quit {quoted}?"), "Force Quit"),
            Signal::Interrupt if !matches!(verb, Verb::Send(_)) => {
                (format!("Interrupt {quoted}?"), "Interrupt")
            }
            _ => {
                let name = signal.name();
                return (format!("Send SIG{name} to {quoted}?"), format!("Send SIG{name}"));
            }
        };
        (title, button.to_owned())
    }

    /// `is sent SIGTERM`.
    fn sent(&self, signal: Signal) -> String {
        match self.os {
            Os::Windows => "is ended".to_owned(),
            _ => format!("is sent SIG{}", signal.name()),
        }
    }

    /// What one signal does to it. `agent`: it is one, and is stopped rather
    /// than forced.
    pub(crate) fn says(&self, signal: Signal, agent: Option<Agent>) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(agent) = agent {
            lines.push(format!(
                "{} stops mid-task; the pane goes back to its shell. `{}` picks the conversation \
                 up.",
                agent.name(),
                agent.resume_command()
            ));
        }
        match signal {
            Signal::Kill if self.os == Os::Windows => lines.push(
                "Windows has no way to ask it: it is ended at once and can’t save anything first."
                    .to_owned(),
            ),
            Signal::Kill => lines.push(
                "SIGKILL to this process alone, never its group: it skips its cleanup — pid \
                 files, children."
                    .to_owned(),
            ),
            Signal::Interrupt => lines.push(
                "It is sent SIGINT alone — it stops safely, as for ⌃C — never the agent or shell \
                 whose group it shares."
                    .to_owned(),
            ),
            Signal::Terminate if agent.is_none() => lines.push(
                "It is sent SIGTERM, by the process Overterm listed — its pid, start and \
                 executable — and nothing else."
                    .to_owned(),
            ),
            _ => {}
        }
        lines
    }

    fn say(&self, verb: Verb, signal: Signal, subject: &Subject, lines: &mut Lines) {
        if signal != Signal::Interrupt || subject.target.is_terraform() {
            lines.0.extend(self.says(signal, subject.as_agent().filter(|_| !forces(verb))));
        }
        let opens = matches!(signal, Signal::User1 | Signal::User2);
        if opens && matches!(&*subject.name, "node" | "bun" | "deno") {
            lines.say(format!(
                "SIG{} to {} opens its debugger on 127.0.0.1:9229, which runs code for any local \
                 user who connects.",
                signal.name(),
                subject.name
            ));
        }
        let acts = matches!(signal, Signal::Terminate | Signal::Interrupt);
        if acts && subject.target.stopped.is_some_and(|by| by != Stopper::Debugger) {
            lines.say("It is stopped: it is continued right after, so it can act on it.");
        }
    }

    /// Which process it is.
    fn identity(&self, subject: &Subject, lines: &mut Lines) {
        lines.0.extend(self.which(&subject.aim, subject.started, subject.command.as_deref()));
    }

    pub(crate) fn which(
        &self,
        aim: &Aim,
        started: Timestamp,
        command: Option<&str>,
    ) -> Vec<String> {
        let mut lines = vec![
            executable(aim.path.as_deref()),
            format!("pid {}, started {}", aim.id.pid, self.time(started)),
        ];
        lines.extend(command.map(|command| format!("Command: {}", displayed(command))));
        lines
    }

    /// `2026-01-02 13:10:00`.
    pub fn time(&self, time: Timestamp) -> String {
        time.to_zoned_datetime(self.zone.clone()).strftime("%Y-%m-%d %H:%M:%S").to_string()
    }

    /// What the person could type instead. `members`: a tree's, parents first,
    /// itself among them.
    pub fn equals(&self, action: Action, id: Id, members: impl Iterator<Item = Id>) -> String {
        let pid = id.pid;
        let or_else = |signal: Signal| match self.os {
            Os::Windows => String::new(),
            _ => format!(" — {} if it can’t be asked", signal.command(self.os, pid)),
        };
        match action {
            Action::InterruptPane => "⌃C in the pane".to_owned(),
            Action::Signal(signal) => signal.command(self.os, pid),
            Action::SignalTree(_) if self.os == Os::Windows => {
                format!(
                    "taskkill /F{}",
                    members.map(|id| format!(" /PID {}", id.pid)).collect::<String>()
                )
            }
            Action::SignalTree(signal) => format!("kill -{} {}", signal.name(), pids(members)),
            Action::SignalGroup(signal) => format!("kill -{} -- -{pid}", signal.name()),
            Action::Suspend => Signal::Stop.command(self.os, pid),
            Action::Resume => Signal::Continue.command(self.os, pid),
            Action::Background => Priority::Background.command(self.os, pid),
            Action::NormalPriority => Priority::Normal.command(self.os, pid),
            Action::LowerPriority => Priority::Nice(10).command(self.os, pid),
            Action::QuitApp => {
                format!("Quit, as its menu’s Quit does{}", or_else(Signal::Terminate))
            }
            Action::ForceQuitApp => format!("Force Quit{}", or_else(Signal::Kill)),
        }
    }

    /// Before `members`, itself first, are stopped until they are resumed.
    pub fn suspend(&self, subject: &Subject, members: &[Aim], scope: Option<String>) -> Question {
        let quoted = quoted(&subject.name, subject.aim.id);
        let names = subject.names();
        let mut lines = Lines(vec![
            "SIGSTOP to each by itself, parents first: nothing is lost, and it uses no CPU until \
             resumed."
                .to_owned(),
        ]);
        if members.len() > 1 {
            lines.say("Stopped with its tree:");
            let name = |id: &Id| names.get(id).map_or("", String::as_str);
            lines.list(members[1..].iter().map(|aim| (aim.id, name(&aim.id))));
        }
        let stays = |member: &&Member| member.refusal.is_some() || member.target.is_terraform();
        lines.left_out("Left running:", subject.tree.iter().filter(stays));
        if subject.target.is_app || subject.target.in_app {
            lines.say(
                "A stopped app stops answering — its windows, its menus, and any app that waits \
                 on a helper of it.",
            );
        }
        if let Some(Write::Release(write)) = &subject.target.write {
            lines.say(format!(
                "A running {}: stopped, it holds its release where it is until resumed.",
                displayed(write)
            ));
        }
        self.identity(subject, &mut lines);
        if !subject.listening.is_empty() {
            lines.say(format!(
                "It listens on {}: connections to it wait while it is stopped.",
                listed_ports(&subject.listening)
            ));
        }
        lines.say(
            "Resume it here, or with Resume All in the page’s header; quitting Overterm asks \
             first.",
        );
        let ids = members.iter().map(|aim| aim.id);
        lines.say(format!("The command it equals: kill -STOP {}", pids(ids)));
        let count = members.len();
        let (title, button) = if count > 1 {
            let title = format!("Suspend {quoted} and its tree — {count} processes?");
            (title, format!("Suspend {count} Processes"))
        } else {
            (format!("Suspend {quoted}?"), "Suspend".to_owned())
        };
        let detail = lines.0.join("\n");
        let is_critical = count > CRITICAL_ABOVE;
        Question { title, scope, detail, button, is_critical, typed_count: None }
    }

    /// Before a pane's job is stopped with its pane, as Suspend Tab does.
    pub fn suspend_pane(&self, subject: &Subject, tab: &str, scope: Option<String>) -> Question {
        let quoted = quoted(&subject.name, subject.aim.id);
        let mut lines = Lines(vec![
            format!(
                "It runs in a pane of “{}”: the pane is suspended with it — its shell first, or \
                 the shell takes the terminal back, then every process in it —, as Suspend Tab \
                 does.",
                displayed(tab)
            ),
            "Resume it with the tab’s Resume, or the pane’s.".to_owned(),
        ]);
        self.identity(subject, &mut lines);
        lines.say(format!(
            "The command it equals: kill -STOP to the pane’s shell, then kill -STOP {} and the \
             rest of the pane",
            subject.aim.id.pid
        ));
        Question {
            title: format!("Suspend {quoted} with its pane?"),
            scope,
            detail: lines.0.join("\n"),
            button: "Suspend Pane".to_owned(),
            ..Question::default()
        }
    }

    /// Before those that were stopped from here go on. `members`: parents
    /// first, with the names they were stopped as.
    pub fn resume(
        &self,
        title: String,
        members: &[(Aim, String)],
        scope: Option<String>,
    ) -> Question {
        let mut lines = Lines(vec![
            "SIGCONT to each by itself, children first, only while it is still the process \
             Activity stopped:"
                .to_owned(),
        ]);
        lines.list(members.iter().map(|(aim, name)| (aim.id, &**name)));
        let ids = pids(members.iter().rev().map(|(aim, _)| aim.id));
        lines.say(format!("The command it equals: kill -CONT {ids}"));
        let button = match members.len() {
            0 | 1 => "Resume".to_owned(),
            count => format!("Resume {count} Processes"),
        };
        Question { title, scope, detail: lines.0.join("\n"), button, ..Question::default() }
    }

    /// Always asked: there is no way back without an administrator.
    pub fn lower_priority(&self, subject: &Subject, nice: i8, scope: Option<String>) -> Question {
        let id = subject.aim.id;
        let mut lines = Lines(Vec::new());
        if self.os == Os::Windows {
            lines.say("It gets the processor after what runs normally.");
        } else {
            lines.say(format!(
                "Its nice goes from {} to {nice}: it gets the CPU after what runs at a lower nice.",
                subject.nice
            ));
            lines.say(
                "It can’t be raised back without an administrator (sudo renice): the system lets \
                 you only lower a process’s priority.",
            );
        }
        if subject.children > 0 {
            lines.say(
                "Only this process: its children keep their own priority; what it starts from now \
                 on inherits it.",
            );
        }
        self.identity(subject, &mut lines);
        let command = Priority::Nice(nice).command(self.os, id.pid);
        lines.say(format!("The command it equals: {command}"));
        let to = if self.os == Os::Windows { String::new() } else { format!(" to nice {nice}") };
        Question {
            title: format!("Lower the priority of {}{to}?", quoted(&subject.name, id)),
            scope,
            detail: lines.0.join("\n"),
            button: "Lower Priority".to_owned(),
            ..Question::default()
        }
    }

    /// Before Force Quit of one that wasn't asked to stop yet: a title and
    /// what is said below.
    pub fn stop_first(&self, subject: &Subject) -> (&'static str, String) {
        let detail = format!(
            "{} is sent SIGTERM by Stop and can clean up; Force Quit ends it at once — asked next \
             with its own sheet: its executable, its command and the command it equals.",
            quoted(&subject.name, subject.aim.id)
        );
        ("SIGKILL skips its cleanup: pid files, children. Stop it first?", detail)
    }

    /// What is said of a signal that didn't go. `None` when it did.
    pub fn answer(&self, answer: &Answer, pid: u32) -> Option<String> {
        Some(match answer {
            Answer::Sent { .. } => return None,
            Answer::Ended { now: Some(now) } => {
                format!("It ended — pid {pid} is now “{}”. Nothing was sent.", displayed(now))
            }
            Answer::Ended { now: None } => "It ended. Nothing was sent.".to_owned(),
            Answer::RunsAnother { path } => format!(
                "It became “{}” since it was listed: nothing was sent — ask again to be asked \
                 about what it runs now.",
                displayed(path.as_deref().map_or("another program", file_name))
            ),
            Answer::Refused(refusal) => refusal.to_string(),
            Answer::Failed(code) => {
                format!("The system refused it: {}.", std::io::Error::from_raw_os_error(*code))
            }
        })
    }
}

pub(crate) fn say_write_lines(write: Option<&Write>) -> Option<String> {
    Some(match write? {
        Write::Terraform(write) => format!(
            "A running {}: SIGTERM or SIGKILL could leave its state locked and half written.",
            displayed(write)
        ),
        Write::Release(write) => format!(
            "A running {}: a release stopped mid-upgrade stays pending-upgrade.",
            displayed(write)
        ),
    })
}

fn say_write(write: Option<&Write>, lines: &mut Lines) {
    lines.0.extend(say_write_lines(write));
}

fn listed_ports(ports: &[u16]) -> String {
    ports.iter().map(|port| format!(":{port}")).collect::<Vec<_>>().join(", ")
}

/// The file it was started from.
pub fn executable(path: Option<&str>) -> String {
    match path {
        Some(path) => format!("Runs {}", displayed(path)),
        None => "Its executable was deleted or replaced: it is named by its pid and start alone."
            .to_owned(),
    }
}

impl Subject {
    /// The agent it is, not one it runs under.
    pub(crate) fn as_agent(&self) -> Option<Agent> {
        self.agent.filter(|_| self.target.class == Class::Agent)
    }
}

/// It is ended without being asked to end.
fn forces(verb: Verb) -> bool {
    matches!(verb, Verb::ForceQuit | Verb::Send(Signal::Kill))
}

/// The names of `aims`, for a question about several.
pub(crate) fn name_of(names: &HashMap<Id, String>, id: Id) -> String {
    displayed(names.get(&id).map_or("a process", String::as_str))
}

#[cfg(test)]
mod tests;
