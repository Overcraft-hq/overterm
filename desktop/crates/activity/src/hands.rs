//! What processes are changed with, one for the app: the core's one way to
//! send a signal, what the app alone knows of its panes, and what was stopped
//! or put in the background from here and waits for the person's word.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, Context, Entity, Task, Window, WindowHandle};
use overterm_activity::held::Held;
use overterm_activity::process::{Id, Os};
use overterm_activity::question::Questions;
use overterm_activity::signal::{Aim, Signal};
use overterm_activity::signals::Signals;
use overterm_activity::snapshot::Snapshot;
use overterm_activity::subject::Known;
use overterm_layout::{PaneId, TabId};
use overterm_terminal::TerminalPane;
use overterm_window::{Workspace, windows};

/// What the page needs of the app to change something.
pub trait Hands: 'static {
    fn signals(&self, cx: &App) -> Arc<Signals>;

    /// The name that a terminal's programs carry.
    fn tag(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<Arc<str>>;

    /// What Suspend Tab stopped, in every window.
    fn suspended(&self, cx: &App) -> HashSet<Id>;

    /// A line typed into a new tab, in the person's own folder. `is_run`: with a
    /// Return after it; else that is the person's.
    fn type_in_new_tab(
        &self,
        line: String,
        is_run: bool,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );
}

/// What was done from here and isn't over.
#[derive(Default)]
pub struct Holding {
    pub(crate) held: Held,
    /// When each was asked to stop. It was only just: Force Quit doesn't ask
    /// whether to try that first.
    asked: HashMap<Id, Instant>,
    /// The person quits and wants them stopped still.
    stays: bool,
}

impl Holding {
    const RECENT: Duration = Duration::from_secs(120);

    pub(crate) fn asked(&mut self, id: Id) {
        self.asked.retain(|_, at| at.elapsed() < Self::RECENT);
        self.asked.insert(id, Instant::now());
    }

    pub(crate) fn was_asked(&self, id: Id) -> bool {
        self.asked.get(&id).is_some_and(|at| at.elapsed() < Self::RECENT)
    }

    /// Everything that is stopped from here, a tree's parents first.
    pub(crate) fn members(&self) -> Vec<(Aim, String)> {
        let all = self.held.suspensions().iter();
        all.flat_map(|it| it.members.iter().cloned()).collect()
    }
}

/// A pane of any window's.
pub(crate) struct Place {
    pub window: WindowHandle<Workspace>,
    pub tab: TabId,
    pub pane: PaneId,
    pub terminal: Entity<TerminalPane>,
    /// There are others in its tab.
    pub is_split: bool,
}

/// The pane whose programs carry that tag. Not from inside a window's own work:
/// that window can't be read then.
pub(crate) fn place_of(tag: &str, hands: &Rc<dyn Hands>, cx: &App) -> Option<Place> {
    windows(cx).into_iter().find_map(|window| {
        let it = window.read(cx).ok()?;
        let has = |terminal: &Entity<TerminalPane>| hands.tag(terminal, cx).as_deref() == Some(tag);
        let (tab, terminal) = it.terminals().find(|(_, terminal)| has(terminal))?;
        let pane = it.pane_of(terminal)?;
        let is_split = it.tabs().of_pane(pane).is_some_and(overterm_layout::Tab::is_split);
        Some(Place { window, tab, pane, terminal: terminal.clone(), is_split })
    })
}

impl crate::Reads {
    /// Who stopped what, which the system doesn't tell.
    pub(crate) fn known(&self, cx: &App) -> Known {
        let held = &self.holding.read(cx).held;
        Known {
            stopped: held.stopped(),
            backgrounded: held.background(),
            suspended: self.hands.suspended(cx),
        }
    }

    /// What went on by itself, or ended, isn't held any more.
    pub(crate) fn observe(&self, snapshot: &Snapshot, cx: &mut App) {
        let clock = snapshot.now.clock;
        self.holding.update(cx, |it, _| it.held.observe(&snapshot.table, clock));
    }

    /// How many processes are stopped from the page.
    pub fn held(&self, cx: &App) -> usize {
        self.holding.read(cx).members().len()
    }

    /// Lets all of them go on, and says which couldn't be: with its number, its
    /// name and why.
    pub fn let_go(&self, cx: &mut App) -> Task<Vec<(u32, String, String)>> {
        let (members, signals) = (self.holding.read(cx).members(), self.hands.signals(cx));
        let (holding, sampler) = (self.holding.clone(), self.readings.read(cx).sampler().clone());
        cx.spawn(async move |cx| {
            let aims: Vec<Aim> = members.iter().map(|it| it.0.clone()).collect();
            let sent = cx.background_executor().spawn(async move {
                let answers = signals.send_to_each(Signal::Continue, &aims);
                (answers, sampler.latest().map_or(0, |it| it.now.clock))
            });
            let (answers, clock) = sent.await;
            let left = holding.update(cx, |it, _| it.held.answered(&answers, clock));
            let questions = Questions::here(Os::HERE);
            let failed = left.into_iter().filter_map(|(aim, answer)| {
                let pid = aim.id.pid;
                let name = members.iter().find(|it| it.0.id == aim.id)?.1.clone();
                Some((pid, name, questions.answer(&answer, pid)?))
            });
            failed.collect()
        })
    }

    /// The person quits and wants them stopped still.
    pub fn leave_stopped(&self, leaves: bool, cx: &mut App) {
        self.holding.update(cx, |it, _| it.stays = leaves);
    }

    /// The app is gone in a moment, and then nobody lets them go on. For a quit
    /// that nobody was asked about: the last window was closed.
    pub fn quits(&self, cx: &mut App) {
        let holding = self.holding.read(cx);
        if !holding.stays {
            let members: Vec<Aim> = holding.members().into_iter().map(|it| it.0).collect();
            self.hands.signals(cx).send_to_each(Signal::Continue, &members);
        }
    }
}
