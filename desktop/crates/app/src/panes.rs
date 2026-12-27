//! The app's terminals by the names that their programs carry. A program that
//! leaves its terminal, or outlives it, is known by them (`overterm-activity`),
//! and what else a pane's programs are given by the app is added here. What a
//! reading of the computer has to know of the app is told from here.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, EntityId, Subscription, Task, Window};
use overterm_activity::context::{self, Tab, Title};
use overterm_activity::origin::{Run, RunKind};
use overterm_activity::pane_set::PaneSet;
use overterm_activity::process::Id;
use overterm_activity::sampler::Sampler;
use overterm_activity::signal::{Aim, Answer, Signal};
use overterm_activity::signals::{Signals, Started};
use overterm_activity::snapshot::{Demand, Level};
use overterm_activity::system;
use overterm_info::{Mask, Readings};
use overterm_platform::Platform;
use overterm_platform::process::ProcessId;
use overterm_terminal::TerminalPane;
use overterm_window::Workspace;

pub struct Panes {
    run: Option<Run>,
    /// How many there have been.
    count: u64,
    tags: HashMap<EntityId, Arc<str>>,
    /// What was started in each, by the name that readings have for it; `None`
    /// while that is found out.
    roots: HashMap<EntityId, Option<(ProcessId, Id)>>,
    readings: Entity<Readings>,
    /// The one way by which the app changes what it didn't start itself.
    signals: Arc<Signals>,
    /// What was stopped in each, the shell first.
    stopped: HashMap<EntityId, Vec<Aim>>,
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
        // Asked at each sending: what runs in the panes is the person's.
        let sampler = readings.read(cx).sampler().clone();
        let started = move || Started::of(&sampler.context(), HashSet::new());
        let signals = Signals::here(std::process::id(), started, platform.is_isolated());
        cx.new(|cx| Self {
            run,
            count: 0,
            tags: HashMap::new(),
            roots: HashMap::new(),
            signals: Arc::new(signals),
            stopped: HashMap::new(),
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
            // It was told to end, which one that is stopped doesn't hear; and
            // what has left its terminal would stay stopped for good.
            if let Some(aims) = this.stopped.remove(&id) {
                this.signals.send_to_each(Signal::Continue, &aims);
            }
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
                let checkout = window.checkout(it);
                Tab {
                    checkout: checkout.map(|it| it.top.display().to_string()),
                    branch: checkout.and_then(|it| it.branch.clone()),
                    ..Tab::new(context::TabId(it.id.number()), title)
                }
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

    /// Stops all that runs in these terminals, read now: a program started a
    /// moment ago would go on under a shell that doesn't. An error says why
    /// nothing was stopped.
    pub fn suspend(
        &mut self,
        panes: Vec<EntityId>,
        programs: Vec<ProcessId>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let tags: Vec<_> = panes.iter().filter_map(|it| self.tags.get(it).cloned()).collect();
        if tags.len() < panes.len() || programs.len() < panes.len() {
            return Task::ready(Err("What runs in it isn’t known.".into()));
        }
        let (signals, sampler) = (self.signals.clone(), self.readings.read(cx).sampler().clone());
        cx.spawn(async move |this, cx| {
            // Of one that was never looked at yet.
            let find = async move {
                let known = |it: ProcessId| Some((it, system::id_of(it)?));
                programs.into_iter().map(known).collect::<Vec<_>>()
            };
            let found = cx.background_executor().spawn(find).await;
            this.update(cx, |this, cx| {
                let found = panes.iter().zip(found);
                this.roots.extend(found.map(|(pane, root)| (*pane, root)));
                this.tell(cx);
            })
            .map_err(|error| error.to_string())?;
            let stop = async move { stop(&tags, &sampler, &signals) };
            let stopped = cx.background_executor().spawn(stop).await?;
            this.update(cx, |this, _| this.stopped.extend(panes.into_iter().zip(stopped)))
                .map_err(|error| error.to_string())
        })
    }

    pub fn resume(&mut self, panes: &[EntityId]) {
        for aims in panes.iter().filter_map(|it| self.stopped.remove(it)) {
            self.signals.send_to_each(Signal::Continue, &aims);
        }
    }

    /// Whatever is stopped goes on: the app ends.
    pub fn resume_all(&mut self) {
        let all: Vec<EntityId> = self.stopped.keys().copied().collect();
        self.resume(&all);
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

    /// What Suspend Tab stopped, in every window.
    pub fn stopped(&self) -> HashSet<Id> {
        self.stopped.values().flatten().map(|it| it.id).collect()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.tags.len()
    }
}

/// What the Activity page changes a process with.
pub struct Hands(pub Entity<Panes>);

impl overterm_activity_page::Hands for Hands {
    fn signals(&self, cx: &App) -> Arc<Signals> {
        self.0.read(cx).signals.clone()
    }

    fn tag(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<Arc<str>> {
        self.0.read(cx).tag(terminal)
    }

    fn suspended(&self, cx: &App) -> HashSet<Id> {
        self.0.read(cx).stopped()
    }

    fn type_in_new_tab(
        &self,
        line: String,
        is_run: bool,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let folder = std::env::home_dir().unwrap_or_else(|| "/".into());
        crate::host::type_in(workspace, folder, line, is_run, window, cx);
    }
}

/// Stops each pane's programs, the shell first, and says what was stopped in
/// each. All of them are looked at before the first is stopped.
fn stop(tags: &[Arc<str>], sampler: &Sampler, signals: &Signals) -> Result<Vec<Vec<Aim>>, String> {
    let context = sampler.context();
    let tabs = tags.iter().filter_map(|tag| context.pane(tag)).map(|it| it.tab).collect();
    let demand = Demand::of(&[Level::Panes(Some(tabs))]);
    let snapshot = sampler.look_up(&demand, Duration::ZERO, |_| true);
    let snapshot = snapshot.ok_or("The system doesn’t say what runs.")?;
    let set = |tag: &Arc<str>| {
        let slice = snapshot.pane(tag).ok_or("What runs in it isn’t known.")?;
        PaneSet::to_suspend(slice, &snapshot, &context.checkouts)
    };
    let sets = tags.iter().map(set).collect::<Result<Vec<_>, &str>>()?;
    let mut all: Vec<Vec<Aim>> = Vec::new();
    for aims in sets {
        let answers = signals.suspend(&aims);
        let first = answers.first().map(|it| it.1.clone());
        if !first.as_ref().is_some_and(Answer::was_sent) {
            // None of the tab is, then.
            all.iter().for_each(|it| drop(signals.send_to_each(Signal::Continue, it)));
            return Err(match first {
                Some(Answer::Refused(why)) => why.to_string(),
                Some(Answer::Ended { .. }) | None => "Nothing runs in it any more.".into(),
                Some(_) => "The system didn’t let its shell be stopped.".into(),
            });
        }
        let stopped = answers.into_iter().filter(|it| it.1.was_sent());
        all.push(stopped.map(|it| it.0).collect());
    }
    Ok(all)
}
