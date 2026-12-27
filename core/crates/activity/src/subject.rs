//! A process as the person is asked about it: what the policy goes by, and
//! what the question names. Read anew when the question is put, and once more
//! when it is answered.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use jiff::Timestamp;

use crate::agent::Agent;
use crate::command::{Write, is_terraform};
use crate::context::{Context, TabId};
use crate::owner::{Owners, PaneRole, Place};
use crate::policy::{Class, Helper, Policy, Stopper, Target};
use crate::process::{Id, Process};
use crate::signal::Aim;
use crate::snapshot::Snapshot;

/// Which processes were stopped or slowed down, and by whom: the system tells
/// neither.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub stopped: HashSet<Id>,
    /// By Suspend Tab.
    pub suspended: HashSet<Id>,
    pub backgrounded: HashSet<Id>,
}

/// One of a tree or a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub aim: Aim,
    pub name: String,
    pub target: Target,
    /// Why it is left out when all are stopped.
    pub refusal: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    pub target: Target,
    pub aim: Aim,
    pub name: String,
    pub started: Timestamp,
    /// Its masked command line.
    pub command: Option<String>,
    /// The tag of the pane where Ctrl-C is typed.
    pub pane: Option<Arc<str>>,
    pub tab: Option<TabId>,
    pub agent: Option<Agent>,
    /// Ctrl-C reaches it only as long as its pane's keyboard is this group's.
    pub group: u32,
    pub parent: Option<Id>,
    pub parent_name: Option<String>,
    pub parent_target: Option<Target>,
    /// How many of its own would go on without it.
    pub children: usize,
    /// The TCP ports it listens on.
    pub listening: Vec<u16>,
    /// A parent that may start it again.
    pub supervisor: Option<(u32, String)>,
    /// Everything below it, parents first.
    pub tree: Vec<Member>,
    /// The others of the group it leads.
    pub group_members: Vec<Member>,
    pub nice: i8,
}

impl Subject {
    /// How much of a tree is looked at.
    pub const MOST: usize = 512;

    /// `None` once it is gone.
    pub fn read(
        id: Id,
        snapshot: &Snapshot,
        owners: &Owners,
        context: &Context,
        known: &Known,
    ) -> Option<Self> {
        Reader::new(snapshot, owners, context, known).subject(id)
    }

    /// Whom a Stop of the tree reaches once the question is answered: those
    /// that were shown, as they were shown, and are to be stopped still. One
    /// that runs another program by now is told apart when it is sent to.
    pub fn tree_to_send(asked: &Self, now: &Self) -> Vec<Aim> {
        let still: HashSet<Id> = now.stopped_with_it().map(|member| member.aim.id).collect();
        let tree = asked.stopped_with_it().filter(|member| still.contains(&member.aim.id));
        std::iter::once(&asked.aim).chain(tree.map(|member| &member.aim)).cloned().collect()
    }

    /// The members that a Stop of the tree reaches.
    pub fn stopped_with_it(&self) -> impl Iterator<Item = &Member> {
        self.tree.iter().filter(|member| member.refusal.is_none())
    }

    /// Whom Suspend stops: it and all below that a Stop of the tree would
    /// reach and that isn't stopped already.
    pub fn to_suspend(&self) -> Vec<Aim> {
        let tree = self.stopped_with_it().filter(|member| member.target.stopped.is_none());
        std::iter::once(&self.aim).chain(tree.map(|member| &member.aim)).cloned().collect()
    }

    pub fn names(&self) -> HashMap<Id, String> {
        let tree = self.tree.iter().map(|member| (member.aim.id, member.name.clone()));
        std::iter::once((self.aim.id, self.name.clone())).chain(tree).collect()
    }
}

/// Reads several with one look at whose group an agent is in.
pub struct Reader<'a> {
    snapshot: &'a Snapshot,
    owners: &'a Owners,
    context: &'a Context,
    known: &'a Known,
    agent_groups: HashSet<u32>,
    policy: Policy,
}

impl<'a> Reader<'a> {
    pub fn new(
        snapshot: &'a Snapshot,
        owners: &'a Owners,
        context: &'a Context,
        known: &'a Known,
    ) -> Self {
        let is_agent = |process: &&Process| {
            let role = owners.get(process.id).and_then(|owner| owner.pane_role);
            !process.is_zombie() && role == Some(PaneRole::Agent)
        };
        let agents = snapshot.table.processes().iter().filter(is_agent);
        Self {
            snapshot,
            owners,
            context,
            known,
            agent_groups: agents.map(|process| process.group).collect(),
            policy: Policy { os: snapshot.os, user: snapshot.user },
        }
    }

    pub fn policy(&self) -> Policy {
        self.policy
    }

    pub fn subject(&self, id: Id) -> Option<Subject> {
        let table = &self.snapshot.table;
        let process = table.get(id)?;
        let facts = self.snapshot.facts.get(&id);
        let owner = self.owners.get(id);
        let parent = table.parent(id);
        let mut tree = table.tree(id);
        tree.truncate(Subject::MOST);
        let mut target = self.target(process);
        let mut group_members = Vec::new();
        if process.group == process.pid() {
            let in_tree: HashSet<Id> = tree.iter().copied().collect();
            let members = table.processes().iter().filter(|member| {
                member.group == process.group && member.id != id && !member.is_zombie()
            });
            group_members = members.map(|member| self.member(member)).collect();
            target.leads_group = true;
            target.group_beyond_tree =
                group_members.iter().any(|member| !in_tree.contains(&member.aim.id));
            target.group_holds =
                group_members.iter().find_map(|member| self.policy.group_blocker(&member.target));
        }
        let supervisor = parent
            .filter(|parent| parent.pid() > 1 && parent.pid() != self.context.app)
            .filter(|parent| {
                !matches!(
                    self.class(parent),
                    Class::PaneSession | Class::Overterm | Class::Helper(Helper::Other)
                )
            });
        let live = |id: &Id| table.get(*id).filter(|process| !process.is_zombie());
        Some(Subject {
            aim: self.aim(process),
            name: self.name(process),
            started: self.snapshot.wall_of(id),
            command: facts
                .and_then(|facts| facts.command())
                .map(|command| command.text().to_owned()),
            pane: match owner.map(|owner| &owner.place) {
                Some(Place::Pane(tag)) => Some(tag.clone()),
                _ => None,
            },
            tab: owner.and_then(|owner| owner.tab),
            agent: owner.and_then(|owner| owner.agent).map(|(_, agent)| agent),
            group: process.group,
            parent: parent.map(|parent| parent.id),
            parent_name: parent.map(|parent| self.name(parent)),
            parent_target: parent.map(|parent| self.target(parent)),
            children: table.children(id).filter(|child| !child.is_zombie()).count(),
            listening: facts.map(|facts| facts.ports()).unwrap_or_default(),
            supervisor: supervisor.map(|parent| (parent.pid(), self.name(parent))),
            tree: tree.iter().filter_map(live).map(|member| self.member(member)).collect(),
            group_members,
            nice: process.nice,
            target,
        })
    }

    pub fn aim(&self, process: &Process) -> Aim {
        let program = self.snapshot.program(process.id);
        Aim::new(process.id, program.and_then(|program| program.path.clone()))
    }

    fn name(&self, process: &Process) -> String {
        self.snapshot.name(process.id).to_owned()
    }

    fn member(&self, process: &Process) -> Member {
        let target = self.target(process);
        let refusal = self.policy.bulk_refusal(&target);
        Member { aim: self.aim(process), name: self.name(process), target, refusal }
    }

    fn class(&self, process: &Process) -> Class {
        if process.pid() == self.context.app {
            return Class::Overterm;
        }
        let Some(owner) = self.owners.get(process.id) else { return Class::Elsewhere };
        match owner.place {
            Place::Overterm => Class::Helper(Helper::Other),
            // What runs in its tabs is the person's.
            Place::AnotherOverterm if self.is_app(process) || self.is_overterm(process) => {
                Class::AnotherOverterm
            }
            Place::Engine(_) => Class::Engine,
            Place::System => Class::System,
            Place::LeftBehind => Class::LeftBehind,
            Place::Pane(_) => match owner.pane_role {
                Some(PaneRole::Session | PaneRole::Shell) => Class::PaneSession,
                Some(PaneRole::Agent) => Class::Agent,
                Some(PaneRole::AgentChild) => Class::AgentChild,
                _ if owner.marks.left_terminal => Class::LeftTerminal,
                _ => Class::PaneJob,
            },
            _ => Class::Elsewhere,
        }
    }

    fn is_app(&self, process: &Process) -> bool {
        self.context.running_apps.contains_key(&process.pid())
    }

    fn is_overterm(&self, process: &Process) -> bool {
        let program = self.snapshot.program(process.id);
        program.is_some_and(|program| program.words.overterm.is_some())
    }

    pub fn target(&self, process: &Process) -> Target {
        let program = self.snapshot.program(process.id);
        let class = self.class(process);
        let marks = self.owners.get(process.id).map(|owner| owner.marks).unwrap_or_default();
        let is_app = self.is_app(process);
        let stopped = process.is_stopped().then(|| {
            if process.traced {
                Stopper::Debugger
            } else if self.known.stopped.contains(&process.id) {
                Stopper::Activity
            } else if self.known.suspended.contains(&process.id) {
                Stopper::SuspendTab
            } else if process.terminal.is_some() {
                Stopper::JobControl
            } else {
                Stopper::Unknown
            }
        });
        Target {
            is_zombie: process.is_zombie(),
            in_foreground: process.in_foreground(),
            group_holds_agent: class == Class::Agent || self.agent_groups.contains(&process.group),
            write: self.write(process),
            is_detached: process.ignores_hang_up || marks.detached || marks.nohup,
            is_app,
            in_app: !is_app && program.is_some_and(|program| program.words.app.is_some()),
            stopped,
            is_backgrounded: self.known.backgrounded.contains(&process.id),
            ..Target::new(class, process.pid(), process.users)
        }
    }

    /// The change it is in the middle of. One of terraform's whose command
    /// line isn't read may be: it is one until it says otherwise.
    fn write(&self, process: &Process) -> Option<Write> {
        let program = self.snapshot.program(process.id);
        if let Some(command) = program.and_then(|program| program.command.as_ref()) {
            return command.write().cloned();
        }
        let name = program.map_or(&*process.short_name, |program| program.executable());
        is_terraform(name).then(|| Write::Terraform(name.to_owned()))
    }
}
