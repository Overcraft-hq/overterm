//! The app's terminals by the names that their programs carry. A program that
//! leaves its terminal, or outlives it, is known by them (`overterm-activity`),
//! and what else a pane's programs are given by the app is added here.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, EntityId};
use overterm_activity::origin::{Run, RunKind};
use overterm_activity::system;
use overterm_platform::Platform;
use overterm_platform::process::ProcessId;
use overterm_terminal::TerminalPane;

pub struct Panes {
    run: Option<Run>,
    /// How many there have been.
    count: u64,
    tags: HashMap<EntityId, Arc<str>>,
}

impl Panes {
    pub fn new(platform: &Platform, cx: &mut App) -> Entity<Self> {
        let kind = match () {
            () if platform.is_isolated() => RunKind::Isolated,
            () if cfg!(debug_assertions) => RunKind::Dev,
            () => RunKind::Release,
        };
        // Without a start it could be another's: then nothing is marked.
        let run = system::id_of(ProcessId::current()).map(|id| Run { kind, id });
        cx.new(|_| Self { run, count: 0, tags: HashMap::new() })
    }

    /// A name that no other pane has had, of this run or an earlier one.
    pub fn name(&mut self) -> Option<Arc<str>> {
        let id = self.run?.id;
        self.count += 1;
        Some(format!("{}-{}-{}", id.pid, id.start, self.count).into())
    }

    /// What all that runs in the pane of this name gets in its environment.
    pub fn variables(&self, tag: &str) -> Vec<(String, String)> {
        let own = self.run.iter().flat_map(|run| run.in_pane(tag));
        own.map(|(name, value)| (name.to_owned(), value)).collect()
    }

    /// A terminal has that name until it is gone.
    pub fn enter(&mut self, pane: &Entity<TerminalPane>, tag: Arc<str>, cx: &mut Context<Self>) {
        let id = pane.entity_id();
        self.tags.insert(id, tag);
        cx.observe_release(pane, move |this, _, _| drop(this.tags.remove(&id))).detach();
    }

    #[cfg(test)]
    pub fn tag(&self, pane: &Entity<TerminalPane>) -> Option<Arc<str>> {
        self.tags.get(&pane.entity_id()).cloned()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.tags.len()
    }
}
