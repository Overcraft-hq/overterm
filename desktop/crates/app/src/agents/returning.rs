//! Which agent runs in each pane, and which conversation it has: what the session's file
//! says of it, and what it begins with again the next time.

use std::path::{Path, PathBuf};

use gpui::{Context, Entity, EntityId};
use overterm_activity::agent::Agent;
use overterm_agents::start::{Conversation, Had, Kept};
use overterm_layout::SavedAgent;
use overterm_terminal::TerminalPane;
use overterm_usage::claude::Claude;
use overterm_usage::places::Places;

use super::Agents;
use super::starts::{Isolated, Starts, Wanted};
use crate::panes::Running;

/// What is known of a pane's agent.
pub(super) struct Known {
    agent: Agent,
    had: Had,
    /// It was seen to run in that pane. Before that it is only expected there.
    is_seen: bool,
}

/// What a look at the panes found: `None` where no agent runs. A pane that nothing is
/// known of isn't among them.
pub type Found = Vec<(EntityId, Option<(Agent, Had)>)>;

/// The agent that the file's word is about.
fn named(command: &str) -> Option<Agent> {
    Agent::ALL.into_iter().find(|it| it.command() == command)
}

/// One of the last time, by what the file says. `home` stands for no folder: the shell
/// was there.
pub fn kept(saved: &SavedAgent, folder: Option<PathBuf>, home: PathBuf) -> Option<Kept> {
    let had = match &saved.session {
        Some(name) => Had::Named(name.clone()),
        None if saved.is_new => Had::Nothing,
        None => Had::Unknown,
    };
    Some(Kept { agent: named(&saved.agent)?, folder: folder.unwrap_or(home), had })
}

impl Starts {
    /// Adds each agent's conversation. Claude Code says its own while it runs; of the
    /// others only the command line is known. It reads the disk.
    pub(super) fn conversations(&self, running: Vec<(EntityId, Option<Running>)>) -> Found {
        let is_claude = |it: &(EntityId, Option<Running>)| matches!(&it.1, Some(it) if it.agent == Agent::Claude);
        let claude = running.iter().any(is_claude).then(|| {
            let variable = |name: &str| self.environment.get(name).map(ToOwned::to_owned);
            Claude::new(Places::find(&self.home, variable).claude)
        });
        let had = |it: Running| {
            let own = claude.as_ref().filter(|_| it.agent == Agent::Claude);
            let own =
                own.and_then(|claude| Some((claude, claude.conversation(it.pid, it.started)?)));
            let had = match (own, it.resumes) {
                (Some((claude, name)), _) => match claude.log_of(&name, &it.folder) {
                    Some(_) => Had::Named(name),
                    None => Had::Nothing,
                },
                (None, Some(name)) => Had::Named(name),
                (None, None) => Had::Unknown,
            };
            (it.agent, had)
        };
        running.into_iter().map(|(pane, it)| (pane, it.map(had))).collect()
    }
}

impl Agents {
    /// The person's own folder.
    pub fn home(&self) -> &Path {
        &self.starts.home
    }

    /// Reads which conversation each of those has, on a thread that may wait.
    pub fn conversations(
        &self,
    ) -> impl Fn(Vec<(EntityId, Option<Running>)>) -> Found + Send + use<> {
        let starts = self.starts.clone();
        move |running| starts.conversations(running)
    }

    /// What such a look found.
    pub fn takes_running(&mut self, found: Found) {
        for (pane, running) in found {
            match running {
                Some((agent, had)) => {
                    self.running.insert(pane, Known { agent, had, is_seen: true });
                }
                // One that is still to begin isn't gone, whether its tab was ever looked
                // at or not: the app may be quit before that.
                None => {
                    let is_seen = self.running.get(&pane).is_some_and(|it| it.is_seen);
                    if is_seen || !self.started.contains_key(&pane) {
                        self.running.remove(&pane);
                    }
                }
            }
        }
    }

    /// What the session's file says of a pane's agent.
    pub fn saved(&self, pane: &Entity<TerminalPane>) -> Option<SavedAgent> {
        let Known { agent, had, .. } = self.running.get(&pane.entity_id())?;
        let session = match had {
            Had::Named(name) => Some(name.clone()),
            Had::Nothing | Had::Unknown => None,
        };
        let is_new = *had == Had::Nothing;
        // Also of one that isn't after all: the next time the person is asked again.
        let isolated = self.started.get(&pane.entity_id()).and_then(|it| it.isolated());
        Some(SavedAgent {
            agent: agent.command().to_owned(),
            session,
            isolation: isolated.map(str::to_owned),
            is_new,
            place: 0,
        })
    }

    /// It runs where no look at the panes sees it: what is known is that it was started.
    pub(super) fn expects(&mut self, pane: EntityId, agent: Agent) {
        self.running.insert(pane, Known { agent, had: Had::Unknown, is_seen: false });
    }

    /// The pane is one of the last time, and an agent ran in it: it goes on there.
    pub fn goes_on(
        &mut self,
        pane: &Entity<TerminalPane>,
        kept: Kept,
        conversation: Conversation,
        isolation: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Kept { agent, folder, had } = kept;
        self.running.insert(pane.entity_id(), Known { agent, had, is_seen: false });
        let isolated = isolation.filter(|it| it != "none").map(Isolated::by);
        self.begin(
            pane,
            Wanted { conversation, folder: Some(folder), isolated, ..Wanted::new(agent) },
            false,
            cx,
        );
    }
}
