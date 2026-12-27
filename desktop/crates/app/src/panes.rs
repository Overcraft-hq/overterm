//! The app's terminals by the names that their programs carry. A program that
//! leaves its terminal, or outlives it, is known by them (`overterm-activity`),
//! and what else a pane's programs are given by the app is added here. What a
//! reading of the computer has to know of the app is told from here.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, EntityId, Subscription, Task};
use overterm_activity::context::{self, Tab, Title};
use overterm_activity::origin::{Run, RunKind};
use overterm_activity::process::Id;
use overterm_activity::system;
use overterm_info::{Mask, Readings};
use overterm_platform::Platform;
use overterm_platform::process::ProcessId;
use overterm_terminal::TerminalPane;

pub struct Panes {
    run: Option<Run>,
    /// How many there have been.
    count: u64,
    tags: HashMap<EntityId, Arc<str>>,
    /// What was started in each, by the name that readings have for it; `None`
    /// while that is found out.
    roots: HashMap<EntityId, Option<(ProcessId, Id)>>,
    readings: Entity<Readings>,
    /// A reading may be the first after a pane was opened: what is known of
    /// them is told again after each. While nobody looks there is none.
    _telling: Subscription,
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
        let readings = Readings::new(cx);
        cx.new(|cx| Self {
            run,
            count: 0,
            tags: HashMap::new(),
            roots: HashMap::new(),
            _telling: cx.observe(&readings, |this: &mut Self, _, cx| this.tell(cx)),
            readings,
        })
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
        let gone = cx.observe_release(pane, move |this, _, _| {
            this.tags.remove(&id);
            this.roots.remove(&id);
        });
        gone.detach();
    }

    pub fn readings(&self) -> &Entity<Readings> {
        &self.readings
    }

    /// Tells the sampler of every window's tabs and panes. Not from inside a
    /// window's own work, which can't be read then.
    pub fn tell(&mut self, cx: &mut Context<Self>) {
        let mut known = context::Context::new(std::process::id());
        known.run = self.run;
        let windows = overterm_window::windows(cx);
        let mut panes = Vec::new();
        for window in windows {
            let Ok(window) = window.read(cx) else { continue };
            let tab = |it: &overterm_layout::Tab| {
                let title = Title::masked(it.title(), &Mask);
                Tab::new(context::TabId(it.id.number()), title)
            };
            known.tabs.extend(window.tabs().iter().map(tab));
            let terminals = window.terminals().map(|(tab, it)| {
                (context::TabId(tab.number()), it.entity_id(), it.read(cx).root())
            });
            panes.extend(terminals);
        }
        for (tab, pane, program) in panes {
            let Some(tag) = self.tags.get(&pane).cloned() else { continue };
            let root = program.and_then(|it| self.root(pane, it, cx));
            known.panes.push(context::Pane { tag, tab, root, terminal: None });
        }
        let sampler = self.readings.read(cx).sampler();
        if *sampler.context() != known {
            sampler.set_context(known);
        }
    }

    /// Asked of the system once, which on Windows lists every process for it.
    fn root(&mut self, pane: EntityId, program: ProcessId, cx: &mut Context<Self>) -> Option<Id> {
        if let Some(known) = self.roots.get(&pane) {
            return known.filter(|it| it.0 == program).map(|it| it.1);
        }
        self.roots.insert(pane, None);
        let finding = cx.background_executor().spawn(async move { system::id_of(program) });
        let found: Task<()> = cx.spawn(async move |this, cx| {
            let Some(id) = finding.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(root) = this.roots.get_mut(&pane) {
                    *root = Some((program, id));
                    this.tell(cx);
                }
            });
        });
        found.detach();
        None
    }

    pub fn tag(&self, pane: &Entity<TerminalPane>) -> Option<Arc<str>> {
        self.tags.get(&pane.entity_id()).cloned()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.tags.len()
    }
}
