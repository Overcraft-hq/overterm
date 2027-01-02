//! What goes on running when panes are closed: what outlives its terminal, and
//! what its shell decides about.

use std::collections::HashSet;

use crate::command::is_terraform;
use crate::context::Context;
use crate::pane_set::{Exclusion, PaneSet};
use crate::process::{Id, Process};
use crate::signal::Aim;
use crate::snapshot::Snapshot;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Survivor {
    pub aim: Aim,
    pub name: String,
    /// The TCP ports it listens on.
    pub ports: Vec<u16>,
    pub ignores_hang_up: bool,
}

impl Survivor {
    /// `acme-server (pid 4242) :3001`.
    pub fn label(&self) -> String {
        let ports = self.ports.iter().take(3).map(|port| format!(" :{port}"));
        format!("{} (pid {}){}", self.name, self.aim.id.pid, ports.collect::<String>())
    }
}

/// The survivors of one tab, or of several panes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Survivors {
    pub keep_running: Vec<Survivor>,
    /// Background jobs: a shell hangs up on those it didn't disown.
    pub shell_decides: Vec<Survivor>,
    /// Terraform's: named, and never offered to be stopped, which could leave
    /// a state locked.
    pub terraform: Vec<Survivor>,
    /// What was started from here and has nothing to do with it any more: a
    /// tmux, an app.
    pub unaffected: Vec<String>,
}

const TICK: &str = "Tick what to stop too; what you leave unticked is kept, and never offered for \
    a bulk Stop.";

impl Survivors {
    /// How many can be ticked in one question.
    pub const MOST: usize = 20;
    /// How many are named without a tick.
    const NAMED: usize = 5;

    pub fn of(tags: &[&str], snapshot: &Snapshot, context: &Context) -> Self {
        let table = &snapshot.table;
        let mut survivors = Self::default();
        let mut seen = HashSet::new();
        for tag in tags {
            // Its own shell would be among them where nobody knows it yet.
            let slice = snapshot.pane(tag).filter(|slice| slice.is_known);
            let Some(slice) = slice else { continue };
            let terminal = context.pane(tag).and_then(|pane| pane.terminal);
            let set = PaneSet::of(slice, snapshot, terminal, &context.checkouts);
            let in_tree: HashSet<Id> = slice.tree.iter().copied().collect();
            // Closing ends these itself.
            let is_session = |id: Id| slice.is_session(id, snapshot);
            let mut look = |id: Id| {
                let process = table.get(id).filter(|process| !process.is_zombie())?;
                seen.insert(id).then_some(process)
            };
            for &id in set.members.iter().filter(|id| !is_session(**id)) {
                let Some(process) = look(id) else { continue };
                let place = if !in_tree.contains(&id) || process.terminal.is_none() {
                    &mut survivors.keep_running
                } else if !process.in_foreground()
                    && table.parent(id).is_some_and(|parent| {
                        !in_tree.contains(&parent.id) || is_session(parent.id)
                    })
                {
                    // It leads a background job, whose group is hung up on.
                    &mut survivors.shell_decides
                } else {
                    continue;
                };
                place.extend(survivor(process, snapshot, context));
            }
            for &(id, why) in &set.left_out {
                let Some(process) = look(id) else { continue };
                match why {
                    Exclusion::IgnoresHangUp => {
                        survivors.keep_running.extend(survivor(process, snapshot, context));
                    }
                    Exclusion::Detached | Exclusion::App => {
                        let app =
                            snapshot.program(id).and_then(|program| program.words.app.clone());
                        let name =
                            app.map_or_else(|| snapshot.name(id).to_owned(), |app| app.to_string());
                        if !survivors.unaffected.contains(&name) {
                            survivors.unaffected.push(name);
                        }
                    }
                    Exclusion::OtherTerminal | Exclusion::AnotherPane | Exclusion::Below => {}
                }
            }
        }
        let is_write = |survivor: &mut Survivor| {
            let program = snapshot.program(survivor.aim.id);
            is_terraform(program.map_or(&survivor.name, |program| program.executable()))
        };
        for list in [&mut survivors.keep_running, &mut survivors.shell_decides] {
            survivors.terraform.extend(list.extract_if(.., is_write));
        }
        survivors.keep_running.truncate(Self::MOST);
        survivors.shell_decides.truncate(Self::MOST - survivors.keep_running.len());
        survivors.terraform.truncate(Self::NAMED);
        survivors.unaffected.truncate(Self::NAMED);
        survivors
    }

    /// Those with a tick.
    pub fn all(&self) -> impl Iterator<Item = &Survivor> {
        self.keep_running.iter().chain(&self.shell_decides)
    }

    pub fn is_empty(&self) -> bool {
        !self.goes_on() && self.shell_decides.is_empty()
    }

    /// Something runs on for certain: closing asks.
    pub fn goes_on(&self) -> bool {
        !self.keep_running.is_empty() || !self.terraform.is_empty()
    }

    /// What the question says, each on its line.
    pub fn listed(&self) -> String {
        let labels =
            |list: &[Survivor]| list.iter().map(Survivor::label).collect::<Vec<_>>().join(", ");
        let mut lines = Vec::new();
        if !self.keep_running.is_empty() {
            lines.push(format!("Will keep running: {}.", labels(&self.keep_running)));
        }
        if !self.shell_decides.is_empty() {
            lines.push(format!(
                "Its shell decides: {} — a shell hangs up background jobs it didn’t disown.",
                labels(&self.shell_decides)
            ));
        }
        match &*self.unaffected {
            [] => {}
            [one] => lines.push(format!("{one}, started here, is not affected.")),
            [first @ .., last] => lines
                .push(format!("{} and {last}, started here, are not affected.", first.join(", "))),
        }
        if !self.terraform.is_empty() {
            lines.push(format!(
                "Terraform goes on: {} — never stopped here; Interrupt it from Activity, or it may \
                 leave its state locked.",
                labels(&self.terraform)
            ));
        }
        lines.join("\n")
    }

    /// For the close of a window, or of the app: each tab's with its title. A
    /// process is listed with the first of them, and tabs that leave nothing
    /// aren't.
    pub fn of_tabs(tabs: impl IntoIterator<Item = (String, Self)>) -> Vec<(String, Self)> {
        let mut seen = HashSet::new();
        let mut room = Self::MOST;
        let mut of_tabs = Vec::new();
        for (title, mut survivors) in tabs {
            for list in [&mut survivors.keep_running, &mut survivors.shell_decides] {
                list.retain(|survivor| seen.insert(survivor.aim.id));
                list.truncate(room);
                room -= list.len();
            }
            survivors.terraform.retain(|survivor| seen.insert(survivor.aim.id));
            if !survivors.is_empty() || !survivors.unaffected.is_empty() {
                of_tabs.push((title, survivors));
            }
        }
        of_tabs
    }

    /// What is said of all tabs together.
    pub fn said(of_tabs: &[(String, Self)]) -> String {
        let mut lines: Vec<String> = match of_tabs {
            [] => return String::new(),
            [(_, only)] => vec![only.listed()],
            _ => of_tabs
                .iter()
                .map(|(title, survivors)| format!("In “{title}”:\n{}", survivors.listed()))
                .collect(),
        };
        if of_tabs.iter().any(|(_, survivors)| survivors.all().next().is_some()) {
            lines.push(TICK.to_owned());
        }
        lines.join("\n")
    }
}

/// `None` for what isn't the person's to stop, or was kept.
fn survivor(process: &Process, snapshot: &Snapshot, context: &Context) -> Option<Survivor> {
    let id = process.id;
    if !process.is_own(snapshot.user) || context.kept.contains(&id) {
        return None;
    }
    let facts = snapshot.facts.get(&id);
    let mut ports = facts.map(|facts| facts.ports()).unwrap_or_default();
    ports.sort_unstable();
    Some(Survivor {
        aim: Aim::new(id, snapshot.program(id).and_then(|program| program.path.clone())),
        name: snapshot.name(id).to_owned(),
        ports,
        ignores_hang_up: process.ignores_hang_up,
    })
}

#[cfg(test)]
mod tests;
